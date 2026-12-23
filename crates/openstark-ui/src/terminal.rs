//! 行内终端视图：支持本地 PTY 与远端 agent PTY 两种数据通道。
//!
//! 支持键盘输入（含常用控制键与方向键序列）、鼠标滚轮回滚、
//! 选择复制、按视图尺寸自动调整行列数。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Context, FocusHandle, FontStyle, FontWeight, HighlightStyle, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, Render, ScrollEvent, SharedString, StyledText,
    TextStyle, Window, div, px,
};
use gpui_component::ActiveTheme;
use openstark_terminal::{PtySession, TerminalSession, spawn_command, spawn_shell};

/// 等宽字体尺寸。
const FONT_SIZE: f32 = 13.;
/// 行高。
const LINE_HEIGHT: f32 = 20.;
/// 字符宽度（等宽字体近似值，用于计算列数）。
const CHAR_WIDTH: f32 = 8.;

/// 终端输入输出后端。
pub enum TerminalBackend {
    /// 本地 PTY（ConPTY / sh）。
    Local {
        /// PTY 会话。
        pty: PtySession,
        /// 输出通道。
        rx: async_channel::Receiver<Vec<u8>>,
    },
    /// 远端 agent PTY（经 `RemoteHandle` 转发，事件由 shell 转投）。
    Remote {
        /// 远端 PTY 会话 id。
        session_id: u64,
        /// 远端句柄。
        handle: openstark_remote::RemoteHandle,
        /// 输出通道（原始字节）。
        rx: async_channel::Receiver<Vec<u8>>,
    },
}

/// 终端视图。
pub struct TerminalView {
    session: TerminalSession,
    backend: Option<TerminalBackend>,
    stop: Arc<AtomicBool>,
    columns: usize,
    rows: usize,
    shell: Option<String>,
    error: Option<String>,
    /// 最近一次的终端区域尺寸（逻辑像素），用于计算行列数与适配。
    viewport: Option<(f32, f32)>,
    /// 选择起点（行, 列）。
    selection_start: Option<(usize, usize)>,
    /// 选择终点（行, 列）。
    selection_end: Option<(usize, usize)>,
    /// 键盘焦点（延迟到首次渲染创建）。
    focus_handle: Option<FocusHandle>,
    /// 最近一次绘制捕获的可用区域尺寸。
    pending_size: std::rc::Rc<std::cell::Cell<Option<(f32, f32)>>>,
}

impl TerminalView {
    /// 用已有解析会话构造视图（不启动 PTY；供回放与测试）。
    pub fn from_session(session: TerminalSession, columns: usize, rows: usize) -> Self {
        Self {
            session,
            backend: None,
            stop: Arc::new(AtomicBool::new(false)),
            columns: columns.max(2),
            rows: rows.max(1),
            shell: None,
            error: None,
            viewport: None,
            selection_start: None,
            selection_end: None,
            focus_handle: None,
            pending_size: std::rc::Rc::new(std::cell::Cell::new(None)),
        }
    }

    /// 创建终端并启动本机 shell。
    pub fn new(columns: usize, rows: usize) -> Self {
        let mut view = Self::from_session(TerminalSession::new(columns, rows), columns, rows);
        let stop = view.stop.clone();
        match spawn_shell(columns as u16, rows as u16, None) {
            Ok(mut pty) => match pty.start_reader(stop) {
                Ok(rx) => {
                    view.shell = Some(if cfg!(target_os = "windows") {
                        "powershell.exe".into()
                    } else {
                        "sh".into()
                    });
                    view.backend = Some(TerminalBackend::Local { pty, rx });
                }
                Err(err) => view.error = Some(format!("读取 PTY 输出失败: {err}")),
            },
            Err(err) => view.error = Some(format!("启动 shell 失败: {err}")),
        }
        view
    }

    /// 创建终端并启动指定的本地 shell（设置页配置的 shell 路径）。
    pub fn new_with_shell(columns: usize, rows: usize, program: &str) -> Self {
        let mut view = Self::from_session(TerminalSession::new(columns, rows), columns, rows);
        let stop = view.stop.clone();
        match spawn_command(program, &[], None, columns as u16, rows as u16) {
            Ok(mut pty) => match pty.start_reader(stop) {
                Ok(rx) => {
                    view.shell = Some(program.to_owned());
                    view.backend = Some(TerminalBackend::Local { pty, rx });
                }
                Err(err) => view.error = Some(format!("读取 PTY 输出失败: {err}")),
            },
            Err(err) => view.error = Some(format!("启动 shell 失败: {err}")),
        }
        view
    }

    /// 创建终端并在 PTY 中运行指定命令（任务运行器用）。
    pub fn new_command(program: &str, args: &[&str], cwd: Option<&std::path::Path>) -> Self {
        let columns = 110usize;
        let rows = 30usize;
        let mut view = Self::from_session(TerminalSession::new(columns, rows), columns, rows);
        let stop = view.stop.clone();
        match spawn_command(program, args, cwd, columns as u16, rows as u16) {
            Ok(mut pty) => match pty.start_reader(stop) {
                Ok(rx) => {
                    view.shell = Some(format!("{program} {}", args.join(" ")));
                    view.backend = Some(TerminalBackend::Local { pty, rx });
                }
                Err(err) => view.error = Some(format!("读取 PTY 输出失败: {err}")),
            },
            Err(err) => view.error = Some(format!("启动命令失败: {err}")),
        }
        view
    }

    /// 创建远端终端视图（不启动本地 shell；输出由 shell 从 agent 事件转投）。
    pub fn remote(
        columns: usize,
        rows: usize,
        session_id: u64,
        handle: openstark_remote::RemoteHandle,
        rx: async_channel::Receiver<Vec<u8>>,
        label: impl Into<String>,
    ) -> Self {
        let mut view = Self::from_session(TerminalSession::new(columns, rows), columns, rows);
        view.shell = Some(format!("{} · 远端", label.into()));
        view.backend = Some(TerminalBackend::Remote {
            session_id,
            handle,
            rx,
        });
        view
    }

    /// 远端会话 id（本地终端为 `None`）。
    pub fn remote_session_id(&self) -> Option<u64> {
        match &self.backend {
            Some(TerminalBackend::Remote { session_id, .. }) => Some(*session_id),
            _ => None,
        }
    }

    /// 向终端写入原始输入。
    pub fn write(&mut self, data: &[u8]) -> anyhow::Result<()> {
        match self.backend.as_mut() {
            Some(TerminalBackend::Local { pty, .. }) => {
                pty.write(data)?;
                Ok(())
            }
            Some(TerminalBackend::Remote {
                session_id, handle, ..
            }) => handle
                .pty_write(*session_id, data)
                .map_err(|err| anyhow::anyhow!("{err}")),
            None => anyhow::bail!("终端未启动"),
        }
    }

    /// 调整终端与 PTY 尺寸。
    pub fn resize(&mut self, columns: usize, rows: usize) {
        let columns = columns.max(2);
        let rows = rows.max(1);
        if columns == self.columns && rows == self.rows {
            return;
        }
        self.columns = columns;
        self.rows = rows;
        self.session.resize(self.columns, self.rows);
        match self.backend.as_ref() {
            Some(TerminalBackend::Local { pty, .. }) => {
                let _ = pty.resize(self.columns as u16, self.rows as u16);
            }
            Some(TerminalBackend::Remote {
                session_id, handle, ..
            }) => {
                let _ = handle.pty_resize(*session_id, self.columns as u16, self.rows as u16);
            }
            None => {}
        }
    }

    /// 按视图区域逻辑像素计算并应用行列数。
    pub fn fit_viewport(&mut self, width: f32, height: f32) -> bool {
        if width <= 0. || height <= 0. {
            return false;
        }
        if let Some((last_w, last_h)) = self.viewport
            && (last_w - width).abs() < 1.0
            && (last_h - height).abs() < 1.0
        {
            return false;
        }
        self.viewport = Some((width, height));
        let columns = ((width - 24.) / CHAR_WIDTH).floor().max(2.) as usize;
        let rows = ((height - 24.) / LINE_HEIGHT).floor().max(1.) as usize;
        let changed = columns != self.columns || rows != self.rows;
        self.resize(columns, rows);
        changed
    }

    /// 当前历史缓冲行数。
    pub fn history_size(&self) -> usize {
        self.session.history_size()
    }

    /// 排空 PTY 输出并解析，自动回写终端查询应答（如 ConPTY 的 DSR），返回是否有新数据。
    pub fn poll(&mut self) -> bool {
        let Some(rx) = self.backend.as_ref().map(|backend| match backend {
            TerminalBackend::Local { rx, .. } | TerminalBackend::Remote { rx, .. } => rx.clone(),
        }) else {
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
        if changed {
            self.session.set_display_offset(0);
        }
        if let Some((width, height)) = self.pending_size.take() {
            self.fit_viewport(width, height);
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

    /// 发送按键对应的字节序列（返回是否已处理）。
    pub fn handle_key(&mut self, key: &str, ctrl: bool, alt: bool, shift: bool) -> bool {
        let bytes: Vec<u8> = match key {
            "enter" => b"\r".to_vec(),
            "backspace" => {
                if ctrl {
                    b"\x08".to_vec()
                } else {
                    vec![0x7f]
                }
            }
            "tab" => b"\t".to_vec(),
            "escape" => vec![0x1b],
            "up" => b"\x1b[A".to_vec(),
            "down" => b"\x1b[B".to_vec(),
            "right" => b"\x1b[C".to_vec(),
            "left" => b"\x1b[D".to_vec(),
            "home" => b"\x1b[H".to_vec(),
            "end" => b"\x1b[F".to_vec(),
            "pageup" => b"\x1b[5~".to_vec(),
            "pagedown" => b"\x1b[6~".to_vec(),
            "delete" => b"\x1b[3~".to_vec(),
            "insert" => b"\x1b[2~".to_vec(),
            "space" => vec![b' '],
            _ => {
                let Some(key_char) = key_char(key) else {
                    return false;
                };
                if ctrl {
                    // Ctrl+A..Z -> 0x01..0x1A；Ctrl+C 是中断信号
                    let upper = key_char.to_ascii_uppercase();
                    let bytes = upper.as_bytes();
                    if bytes.len() == 1 && bytes[0].is_ascii_uppercase() {
                        let byte = bytes[0] - b'@';
                        if alt { vec![0x1b, byte] } else { vec![byte] }
                    } else {
                        return false;
                    }
                } else if alt {
                    let mut out = vec![0x1b];
                    out.extend_from_slice(key_char.as_bytes());
                    out
                } else {
                    let _ = shift;
                    key_char.as_bytes().to_vec()
                }
            }
        };
        self.write(&bytes).is_ok()
    }

    /// 提取当前选择（或全部可见文本）的字符串。
    pub fn selection_text(&self, all: bool) -> Option<String> {
        let lines = self.screen_lines();
        if all {
            return Some(lines.join("\n"));
        }
        let (Some((sr, sc)), Some((er, ec))) = (self.selection_start, self.selection_end) else {
            return None;
        };
        let ((sr, sc), (er, ec)) = if (sr, sc) <= (er, ec) {
            ((sr, sc), (er, ec))
        } else {
            ((er, ec), (sr, sc))
        };
        let mut out = Vec::new();
        for (row, line) in lines.iter().enumerate() {
            if row < sr || row > er {
                continue;
            }
            let chars: Vec<char> = line.chars().collect();
            let start = if row == sr { sc.min(chars.len()) } else { 0 };
            let end = if row == er {
                ec.min(chars.len())
            } else {
                chars.len()
            };
            if start <= end {
                out.push(chars[start..end].iter().collect::<String>());
            }
        }
        Some(out.join("\n"))
    }

    /// 开始选择（清空旧选择）。
    fn begin_selection(&mut self, row: usize, column: usize) {
        self.selection_start = Some((row, column));
        self.selection_end = Some((row, column));
    }

    /// 更新选择终点。
    fn update_selection(&mut self, row: usize, column: usize) {
        if self.selection_start.is_some() {
            self.selection_end = Some((row, column));
        }
    }

    /// 是否处于选择状态。
    fn has_selection(&self) -> bool {
        matches!(
            (self.selection_start, self.selection_end),
            (Some(start), Some(end)) if start != end
        )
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

    /// 滚动终端历史（正数向上、负数向下）。
    pub fn scroll(&mut self, delta: isize) {
        self.session.scroll_display(delta);
    }

    /// 当前历史偏移。
    pub fn display_offset(&self) -> usize {
        self.session.display_offset()
    }

    /// 聚焦终端（接收键盘输入）。
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = &self.focus_handle {
            handle.focus(window, cx);
        }
    }

    /// 是否已获得焦点。
    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle
            .as_ref()
            .is_some_and(|handle| handle.is_focused(window))
    }

    /// 复制当前选择（`all` 为 true 时复制全部可见文本）到剪贴板。
    pub fn copy_to_clipboard(&self, all: bool, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.selection_text(all) else {
            return false;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        true
    }

    /// 粘贴剪贴板文本。
    pub fn paste_from_clipboard(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(item) = cx.read_from_clipboard()
            && let Some(text) = item.text()
        {
            return self.write(text.as_bytes()).is_ok();
        }
        false
    }

    /// 清空可见屏幕（滚动历史并触发清屏序列）。
    pub fn clear_screen(&mut self) {
        let _ = self.write(b"\x0c");
    }
}

impl Drop for TerminalView {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        match self.backend.as_mut() {
            Some(TerminalBackend::Local { pty, .. }) => pty.kill(),
            Some(TerminalBackend::Remote {
                session_id, handle, ..
            }) => {
                let _ = handle.pty_close(*session_id);
                handle.unregister_pty(*session_id);
            }
            None => {}
        }
    }
}

/// 单键字符事件判定。
fn key_char(key: &str) -> Option<String> {
    if key.chars().count() == 1 {
        Some(key.to_owned())
    } else {
        None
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

        let focus_handle = self
            .focus_handle
            .get_or_insert_with(|| cx.focus_handle())
            .clone();

        let pending_size = self.pending_size.clone();
        let mut root = div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(background)
            .text_color(foreground)
            .p(px(12.))
            .gap(px(4.))
            .track_focus(&focus_handle)
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, _, _, _| {
                        pending_size.set(Some((
                            f32::from(bounds.size.width),
                            f32::from(bounds.size.height),
                        )));
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                let keystroke = &event.keystroke;
                let key = keystroke.key.as_str();
                if key == "c" && keystroke.modifiers.control && this.has_selection() {
                    this.copy_to_clipboard(false, cx);
                    cx.stop_propagation();
                    return;
                }
                if key == "v" && keystroke.modifiers.control {
                    this.paste_from_clipboard(cx);
                    cx.stop_propagation();
                    return;
                }
                if this.handle_key(
                    key,
                    keystroke.modifiers.control,
                    keystroke.modifiers.alt,
                    keystroke.modifiers.shift,
                ) {
                    this.selection_start = None;
                    this.selection_end = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _window, cx| {
                let delta = event.delta.pixel_delta(px(LINE_HEIGHT)).y;
                let lines = (f32::from(delta) / LINE_HEIGHT).round() as isize;
                if lines != 0 {
                    this.scroll(lines);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    if let Some(handle) = &this.focus_handle {
                        handle.focus(window, cx);
                    }
                    let x = f32::from(event.position.x) - 12.;
                    let y = f32::from(event.position.y) - 12.;
                    let row = (y / LINE_HEIGHT).floor().max(0.) as usize;
                    let col = (x / CHAR_WIDTH).floor().max(0.) as usize;
                    if row < this.rows {
                        this.begin_selection(row, col);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
                if event.pressed_button == Some(MouseButton::Left) && this.selection_start.is_some()
                {
                    let x = f32::from(event.position.x) - 12.;
                    let y = f32::from(event.position.y) - 12.;
                    let row = (y / LINE_HEIGHT).floor().max(0.) as usize;
                    let col = (x / CHAR_WIDTH).floor().max(0.) as usize;
                    this.update_selection(row.min(this.rows.saturating_sub(1)), col);
                    cx.notify();
                }
            }));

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
            let text: SharedString = if trimmed.is_empty() {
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

    /// 选择复制：跨行选择返回选中文本。
    #[test]
    fn selection_copy_returns_selected_text() {
        let mut session = TerminalSession::new(20, 4);
        session.feed(b"hello\r\nworld");
        let mut view = TerminalView::from_session(session, 20, 4);
        view.begin_selection(0, 1);
        view.update_selection(1, 3);
        assert!(view.has_selection());
        assert_eq!(view.selection_text(false).as_deref(), Some("ello\nwor"));
        assert_eq!(
            view.selection_text(true),
            Some("hello\nworld\n\n".to_owned())
        );
    }

    /// 视口尺寸适配会更新行列并同步到 PTY 请求。
    #[test]
    fn fit_viewport_updates_columns_and_rows() {
        let session = TerminalSession::new(10, 2);
        let mut view = TerminalView::from_session(session, 10, 2);
        assert!(view.fit_viewport(824., 424.));
        let (cols, rows) = view.size();
        assert_eq!(cols, 100);
        assert_eq!(rows, 20);
        assert!(!view.fit_viewport(824., 424.));
    }
}

#[cfg(test)]
mod command_tests {
    use super::TerminalView;
    use std::time::{Duration, Instant};

    /// 验证 `new_command` 能在 PTY 中运行命令并接收到输出。
    #[test]
    fn new_command_runs_and_emits_output() {
        let dir = std::env::temp_dir().join(format!("openstark-cmd-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let (program, args): (&str, Vec<&str>) = if cfg!(target_os = "windows") {
            ("cmd.exe", vec!["/C", "echo hello-openstark-task"])
        } else {
            ("sh", vec!["-c", "echo hello-openstark-task"])
        };
        let mut view = TerminalView::new_command(program, &args, Some(&dir));
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut lines = Vec::new();
        while Instant::now() < deadline {
            view.poll();
            lines = view.screen_lines();
            if lines
                .iter()
                .any(|line| line.contains("hello-openstark-task"))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            lines
                .iter()
                .any(|line| line.contains("hello-openstark-task")),
            "lines: {lines:?} error: {:?}",
            view.error()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
