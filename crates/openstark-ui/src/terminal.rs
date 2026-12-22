//! 终端视图：PTY + alacritty_terminal 网格的 gpui 自绘。
//!
//! 阶段 0 验证最小闭环：启动 `powershell.exe`（ConPTY），读取输出喂给终端解析，
//! 每帧从网格快照取可见区域，按前景/背景/粗斜体属性绘制文本。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Context, FontStyle, FontWeight, HighlightStyle, IntoElement, Render, StyledText, TextStyle,
    Window, div, px,
};
use gpui_component::ActiveTheme;
use openstark_terminal::{PtySession, TerminalSession, spawn_shell};

/// 等宽字体尺寸。
const FONT_SIZE: f32 = 13.;
/// 行高。
const LINE_HEIGHT: f32 = 20.;

/// 终端视图。
pub struct TerminalView {
    session: TerminalSession,
    pty: Option<PtySession>,
    rx: Option<async_channel::Receiver<Vec<u8>>>,
    stop: Arc<AtomicBool>,
    columns: usize,
    rows: usize,
    shell: Option<String>,
    error: Option<String>,
}

impl TerminalView {
    /// 用已有解析会话构造视图（不启动 PTY；供回放与测试）。
    pub fn from_session(session: TerminalSession, columns: usize, rows: usize) -> Self {
        Self {
            session,
            pty: None,
            rx: None,
            stop: Arc::new(AtomicBool::new(false)),
            columns: columns.max(2),
            rows: rows.max(1),
            shell: None,
            error: None,
        }
    }

    /// 创建终端并启动本机 shell。
    pub fn new(columns: usize, rows: usize) -> Self {
        let mut view = Self {
            session: TerminalSession::new(columns, rows),
            pty: None,
            rx: None,
            stop: Arc::new(AtomicBool::new(false)),
            columns,
            rows,
            shell: None,
            error: None,
        };
        match spawn_shell(columns as u16, rows as u16, None) {
            Ok(mut pty) => match pty.start_reader(view.stop.clone()) {
                Ok(rx) => {
                    view.shell = Some(if cfg!(target_os = "windows") {
                        "powershell.exe".into()
                    } else {
                        "sh".into()
                    });
                    view.rx = Some(rx);
                    view.pty = Some(pty);
                }
                Err(err) => view.error = Some(format!("读取 PTY 输出失败: {err}")),
            },
            Err(err) => view.error = Some(format!("启动 shell 失败: {err}")),
        }
        view
    }

    /// 向终端写入原始输入。
    pub fn write(&mut self, data: &[u8]) -> anyhow::Result<()> {
        match self.pty.as_mut() {
            Some(pty) => pty.write(data),
            None => anyhow::bail!("终端未启动"),
        }
    }

    /// 调整终端与 PTY 尺寸。
    pub fn resize(&mut self, columns: usize, rows: usize) {
        self.columns = columns.max(2);
        self.rows = rows.max(1);
        self.session.resize(self.columns, self.rows);
        if let Some(pty) = self.pty.as_ref() {
            let _ = pty.resize(self.columns as u16, self.rows as u16);
        }
    }

    /// 排空 PTY 输出并解析，自动回写终端查询应答（如 ConPTY 的 DSR），返回是否有新数据。
    pub fn poll(&mut self) -> bool {
        let Some(rx) = self.rx.as_ref() else {
            return false;
        };
        let mut changed = false;
        let mut responses = Vec::new();
        while let Ok(bytes) = rx.try_recv() {
            self.session.feed(&bytes);
            responses.extend_from_slice(&self.session.take_responses());
            changed = true;
        }
        if !responses.is_empty() {
            let _ = self.write(&responses);
        }
        changed
    }

    /// 当前可见屏幕文本（验证/调试用）。
    pub fn screen_lines(&self) -> Vec<String> {
        self.session.screen_lines()
    }

    /// 当前尺寸（列, 行）。
    pub fn size(&self) -> (usize, usize) {
        (self.columns, self.rows)
    }

    /// 启动失败或运行错误信息。
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// 当前 shell 名。
    pub fn shell(&self) -> Option<&str> {
        self.shell.as_deref()
    }

    /// 后台轮询任务：有输出时通知重绘。
    pub fn spawn_refresh(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let updated = this.update(cx, |this, cx| {
                    let changed = this.poll();
                    if changed {
                        cx.notify();
                    }
                    changed
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}

impl Drop for TerminalView {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(pty) = self.pty.as_mut() {
            pty.kill();
        }
    }
}

fn rgb_to_hsla(rgb: (u8, u8, u8)) -> gpui::Hsla {
    gpui::Rgba {
        r: f32::from(rgb.0) / 255.,
        g: f32::from(rgb.1) / 255.,
        b: f32::from(rgb.2) / 255.,
        a: 1.,
    }
    .into()
}

/// 根据终端网格快照计算一行文本的 highlight。
fn line_highlights(
    row: &[(char, openstark_terminal::CellStyle)],
    line_byte_len: usize,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let mut highlights = Vec::new();
    let mut byte_index = 0usize;
    let mut run_start = 0usize;
    let mut current: Option<openstark_terminal::CellStyle> = None;

    for (ch, style) in row {
        let len = ch.len_utf8();
        if byte_index + len > line_byte_len {
            break;
        }
        if current != Some(*style) {
            if let Some(prev) = current
                && run_start < byte_index
            {
                highlights.push((run_start..byte_index, to_highlight(&prev)));
            }
            current = Some(*style);
            run_start = byte_index;
        }
        byte_index += len;
    }
    if let Some(prev) = current
        && run_start < byte_index
    {
        highlights.push((run_start..byte_index, to_highlight(&prev)));
    }
    highlights
}

fn to_highlight(style: &openstark_terminal::CellStyle) -> HighlightStyle {
    HighlightStyle {
        color: style.fg.map(rgb_to_hsla),
        background_color: style.bg.map(rgb_to_hsla),
        font_weight: style.bold().then_some(FontWeight::BOLD),
        font_style: style.italic().then_some(FontStyle::Italic),
        underline: None,
        strikethrough: None,
        fade_out: None,
    }
}

impl Render for TerminalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let foreground = theme.foreground;
        let background = theme.background;
        let muted = theme.muted_foreground;

        let mut root = div()
            .flex()
            .flex_col()
            .size_full()
            .bg(background)
            .text_color(foreground)
            .p(px(12.))
            .gap(px(4.));

        if let Some(error) = &self.error {
            root = root
                .child(format!("终端不可用：{error}"))
                .child(div().text_color(muted).child("阶段 0 仅验证本地 PTY 渲染"));
            return root;
        }

        let snapshot = self.session.snapshot();
        let text_style = TextStyle {
            font_family: theme.mono_font_family.clone(),
            font_size: px(FONT_SIZE).into(),
            line_height: px(LINE_HEIGHT).into(),
            color: foreground,
            ..Default::default()
        };

        // 直接按快照渲染可见屏幕
        for row in &snapshot.rows {
            let line: String = row.iter().map(|(ch, _)| *ch).collect();
            let trimmed = line.trim_end();
            let text: gpui::SharedString = if trimmed.is_empty() {
                " ".into()
            } else {
                trimmed.to_owned().into()
            };
            let byte_len = trimmed.len();
            let highlights = line_highlights(row, byte_len);
            let text_element =
                StyledText::new(text).with_default_highlights(&text_style, highlights);
            root = root.child(div().h(px(LINE_HEIGHT)).child(text_element));
        }

        root
    }
}

#[cfg(test)]
mod tests {
    use super::{TerminalView, line_highlights};
    use gpui::TestAppContext;
    use openstark_terminal::TerminalSession;

    /// 终端视图渲染：ANSI 文本喂入会话后可以正常绘制。
    #[gpui::test]
    fn terminal_view_renders_fed_snapshot(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let mut session = TerminalSession::new(40, 6);
        session.feed(b"\x1b[31mred\x1b[0m normal\r\nsecond");
        let view = TerminalView::from_session(session, 40, 6);
        assert_eq!(view.size(), (40, 6));
        assert_eq!(view.screen_lines()[0], "red normal");
        assert_eq!(view.screen_lines()[1], "second");

        let (_entity, vcx) = cx.add_window_view(|_, _| view);
        vcx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    /// 单行 highlight 按样式分段：颜色、粗体、背景。
    #[test]
    fn line_highlights_split_style_runs() {
        let mut session = TerminalSession::new(10, 2);
        session.feed(b"\x1b[1;31mA\x1b[0mB");
        let snapshot = session.snapshot();
        let row = &snapshot.rows[0];
        let line: String = row.iter().map(|(ch, _)| *ch).collect();
        let trimmed = line.trim_end();
        let highlights = line_highlights(row, trimmed.len());
        assert!(!highlights.is_empty());
        assert!(highlights[0].1.font_weight.is_some());
        assert!(highlights[0].1.color.is_some());
    }
}
