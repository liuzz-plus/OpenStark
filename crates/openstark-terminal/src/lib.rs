//! 终端核心：VT 解析（alacritty_terminal）与 PTY（portable-pty）。
//!
//! 阶段 0 验证渲染所需的最小状态；UI 由 gpui 自绘。

use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term as AlacrittyTerm};
use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor, Processor};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};

/// 已启动的 PTY 会话：主端读写句柄与子进程。
pub struct PtySession {
    /// PTY 主端（读取子进程输出、写入输入、调整尺寸）。
    pub master: Box<dyn portable_pty::MasterPty + Send>,
    /// 子进程句柄。
    pub child: Box<dyn portable_pty::Child + Send + Sync>,
    writer: Option<Box<dyn Write + Send>>,
}

impl PtySession {
    /// 启动读取线程：子进程输出按块写入返回的通道。
    ///
    /// 读取线程在 EOF 或 `stop` 置位后退出。
    pub fn start_reader(
        &mut self,
        stop: Arc<AtomicBool>,
    ) -> anyhow::Result<async_channel::Receiver<Vec<u8>>> {
        let mut reader = self.master.try_clone_reader()?;
        let (tx, rx) = async_channel::unbounded();
        thread::Builder::new()
            .name("openstark-pty-reader".into())
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if tx.send_blocking(buf[..n].to_vec()).is_err() {
                                break;
                            }
                        }
                    }
                }
            })?;
        Ok(rx)
    }

    /// 向 PTY 写入输入（键盘输入、粘贴）。
    pub fn write(&mut self, data: &[u8]) -> anyhow::Result<()> {
        if self.writer.is_none() {
            self.writer = Some(self.master.take_writer()?);
        }
        if let Some(writer) = self.writer.as_mut() {
            writer.write_all(data)?;
            writer.flush()?;
        }
        Ok(())
    }

    /// 调整 PTY 尺寸。
    pub fn resize(&self, columns: u16, rows: u16) -> anyhow::Result<()> {
        self.master.resize(PtySize {
            rows: rows.max(1),
            cols: columns.max(2),
            pixel_width: 0,
            pixel_height: 0,
        })?;
        Ok(())
    }

    /// 终止子进程。
    pub fn kill(&mut self) {
        let _ = self.child.kill();
    }
}

/// 在 PTY 中启动 shell（Windows 为 ConPTY，默认 `powershell.exe`）。
pub fn spawn_shell(
    columns: u16,
    rows: u16,
    cwd: Option<&std::path::Path>,
) -> anyhow::Result<PtySession> {
    let program = if cfg!(target_os = "windows") {
        "powershell.exe"
    } else {
        "sh"
    };
    spawn_command(program, &[], cwd, columns, rows)
}

/// 在 PTY 中启动指定程序。
pub fn spawn_command(
    program: &str,
    args: &[&str],
    cwd: Option<&std::path::Path>,
    columns: u16,
    rows: u16,
) -> anyhow::Result<PtySession> {
    let pty_system = native_pty_system();
    let pair = pty_system.openpty(PtySize {
        rows: rows.max(1),
        cols: columns.max(2),
        pixel_width: 0,
        pixel_height: 0,
    })?;

    let mut command = CommandBuilder::new(program);
    for arg in args {
        command.arg(arg);
    }
    if let Some(dir) = cwd {
        command.cwd(dir);
    }
    let child = pair.slave.spawn_command(command)?;
    drop(pair.slave);

    Ok(PtySession {
        master: pair.master,
        child,
        writer: None,
    })
}

/// 终端尺寸（列 × 行）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermSize {
    /// 列数。
    pub columns: usize,
    /// 行数。
    pub screen_lines: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.screen_lines
    }

    fn screen_lines(&self) -> usize {
        self.screen_lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

/// 单个单元格的渲染属性。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellStyle {
    /// 前景色 RGB；`None` 表示终端默认前景。
    pub fg: Option<(u8, u8, u8)>,
    /// 背景色 RGB；`None` 表示终端默认背景。
    pub bg: Option<(u8, u8, u8)>,
    /// 字符属性位（粗体、斜体、下划线等）。
    pub flags: u16,
}

impl CellStyle {
    /// 是否包含粗体。
    pub fn bold(&self) -> bool {
        self.flags & Flags::BOLD.bits() != 0
    }

    /// 是否包含斜体。
    pub fn italic(&self) -> bool {
        self.flags & Flags::ITALIC.bits() != 0
    }

    /// 是否包含下划线（单线或双线）。
    pub fn underline(&self) -> bool {
        self.flags & Flags::ALL_UNDERLINES.bits() != 0
    }
}

/// 一帧终端屏幕快照：每行每列的字符与样式，以及光标位置。
#[derive(Debug, Clone)]
pub struct ScreenSnapshot {
    /// 列数。
    pub columns: usize,
    /// 行的字符与样式。
    pub rows: Vec<Vec<(char, CellStyle)>>,
    /// 光标 (行, 列)，0 起；隐藏时为 `None`。
    pub cursor: Option<(usize, usize)>,
}

impl ScreenSnapshot {
    /// 纯文本行（去除行尾空白）。
    pub fn plain_lines(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|row| {
                let text: String = row.iter().map(|(ch, _)| *ch).collect();
                text.trim_end().to_owned()
            })
            .collect()
    }
}

/// 终端解析状态：VT 解析 + 网格 + 滚动。
pub struct TerminalSession {
    term: AlacrittyTerm<VoidListener>,
    processor: Processor,
    size: TermSize,
    /// 待回写给 PTY 的终端应答（如 DSR 光标位置报告）。
    responses: Vec<u8>,
    /// 跨块扫描 DSR 序列的尾字节。
    scan_tail: Vec<u8>,
}

impl TerminalSession {
    /// 创建指定尺寸的终端。
    pub fn new(columns: usize, screen_lines: usize) -> Self {
        let size = TermSize {
            columns: columns.max(2),
            screen_lines: screen_lines.max(1),
        };
        Self {
            term: AlacrittyTerm::new(Config::default(), &size, VoidListener),
            processor: Processor::new(),
            size,
            responses: Vec::new(),
            scan_tail: Vec::new(),
        }
    }

    /// 当前尺寸。
    pub fn size(&self) -> TermSize {
        self.size
    }

    /// 向终端输入原始字节并完成 VT 解析。
    pub fn feed(&mut self, bytes: &[u8]) {
        self.collect_queries(bytes);
        self.processor.advance(&mut self.term, bytes);
    }

    /// 取出并清空待回写给 PTY 的终端应答。
    ///
    /// ConPTY 通过 `ESC[6n` 查询光标位置，收到 `ESC[<row>;<col>R` 后才开始渲染输出。
    pub fn take_responses(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.responses)
    }

    /// 扫描 `ESC[6n`（DSR）并生成光标位置应答。
    fn collect_queries(&mut self, bytes: &[u8]) {
        let mut buffer = std::mem::take(&mut self.scan_tail);
        buffer.extend_from_slice(bytes);
        let mut index = 0;
        while index + 4 <= buffer.len() {
            if &buffer[index..index + 4] == b"\x1b[6n" {
                let cursor = self.term.grid().cursor.point;
                let row = cursor.line.0.max(0) + 1;
                let column = cursor.column.0 + 1;
                self.responses
                    .extend_from_slice(format!("\x1b[{row};{column}R").as_bytes());
                index += 4;
            } else {
                index += 1;
            }
        }
        let keep_from = buffer.len().saturating_sub(3);
        self.scan_tail = buffer[keep_from..].to_vec();
    }

    /// 从通道排空当前所有待处理字节并解析。
    pub fn drain(&mut self, rx: &async_channel::Receiver<Vec<u8>>) {
        while let Ok(bytes) = rx.try_recv() {
            self.feed(&bytes);
        }
    }

    /// 读取可见屏幕的纯文本行。
    pub fn screen_lines(&self) -> Vec<String> {
        self.snapshot().plain_lines()
    }

    /// 采集当前可见屏幕的字符与样式快照。
    pub fn snapshot(&self) -> ScreenSnapshot {
        let grid = self.term.grid();
        let columns = self.size.columns;
        let display_offset = grid.display_offset() as i32;
        let mut rows = Vec::with_capacity(self.size.screen_lines);
        for line in 0..self.size.screen_lines {
            let mut row = Vec::with_capacity(columns);
            let grid_line = Line(line as i32 - display_offset);
            for column in 0..columns {
                let cell = &grid[Point::new(grid_line, Column(column))];
                row.push((
                    cell.c,
                    CellStyle {
                        fg: resolve_color(&self.term, cell.fg),
                        bg: resolve_color(&self.term, cell.bg),
                        flags: cell.flags.bits(),
                    },
                ));
            }
            rows.push(row);
        }

        let cursor = Some((
            self.term.grid().cursor.point.line.0.max(0) as usize,
            self.term.grid().cursor.point.column.0,
        ));
        ScreenSnapshot {
            columns,
            rows,
            cursor,
        }
    }

    /// 调整终端尺寸。
    pub fn resize(&mut self, columns: usize, screen_lines: usize) {
        self.size = TermSize {
            columns: columns.max(2),
            screen_lines: screen_lines.max(1),
        };
        self.term.resize(self.size);
    }

    /// 向上滚动历史缓冲（`lines` 为负表示向下）。
    pub fn scroll_display(&mut self, lines: isize) {
        self.term
            .scroll_display(alacritty_terminal::grid::Scroll::Delta(lines as i32));
    }

    /// 历史缓冲行数。
    pub fn history_size(&self) -> usize {
        self.term.grid().history_size()
    }

    /// 从屏幕末尾（或光标）到可见区域顶部的回车换行序列（供复制选择使用）。
    pub fn visible_text(&self) -> String {
        self.screen_lines().join(
            "
",
        )
    }

    /// 在可见屏幕中查找指定位置，返回 (行, 列)。
    pub fn cursor_position(&self) -> Option<(usize, usize)> {
        let point = self.term.grid().cursor.point;
        let display_offset = self.term.grid().display_offset() as i32;
        let row = point.line.0 + display_offset;
        if row < 0 || row as usize >= self.size.screen_lines {
            return None;
        }
        Some((row as usize, point.column.0))
    }

    /// 终端全部行数（可见 + 历史），用于滚动条。
    pub fn total_lines(&self) -> usize {
        self.term.grid().history_size() + self.size.screen_lines
    }

    /// 向上/向下滚动到指定历史偏移（0 为底部，越大越靠前）。
    pub fn set_display_offset(&mut self, offset: usize) {
        let current = self.term.grid().display_offset();
        let delta = offset as isize - current as isize;
        if delta != 0 {
            self.scroll_display(delta);
        }
    }

    /// 当前滚动偏移（0 表示在底部）。
    pub fn display_offset(&self) -> usize {
        self.term.grid().display_offset()
    }
}

/// 将 `alacritty_terminal` 颜色解析为 RGB。
fn resolve_color(term: &AlacrittyTerm<VoidListener>, color: AnsiColor) -> Option<(u8, u8, u8)> {
    let colors = term.colors();
    match color {
        AnsiColor::Named(named) => {
            if let Some(rgb) = colors[named] {
                return Some((rgb.r, rgb.g, rgb.b));
            }
            match named {
                NamedColor::Foreground | NamedColor::BrightForeground => None,
                NamedColor::Background => None,
                NamedColor::Black | NamedColor::DimBlack => Some((0x1c, 0x1c, 0x1e)),
                NamedColor::Red | NamedColor::DimRed => Some((0xff, 0x45, 0x3a)),
                NamedColor::Green | NamedColor::DimGreen => Some((0x32, 0xd7, 0x4d)),
                NamedColor::Yellow | NamedColor::DimYellow => Some((0xff, 0xd6, 0x0a)),
                NamedColor::Blue | NamedColor::DimBlue => Some((0x0a, 0x84, 0xff)),
                NamedColor::Magenta | NamedColor::DimMagenta => Some((0xbf, 0x5a, 0xf2)),
                NamedColor::Cyan | NamedColor::DimCyan => Some((0x64, 0xd2, 0xff)),
                NamedColor::White | NamedColor::DimWhite => Some((0xfa, 0xfa, 0xfa)),
                NamedColor::BrightBlack => Some((0x7a, 0x7a, 0x7e)),
                NamedColor::BrightRed => Some((0xff, 0x69, 0x61)),
                NamedColor::BrightGreen => Some((0x4c, 0xd9, 0x64)),
                NamedColor::BrightYellow => Some((0xff, 0xe6, 0x20)),
                NamedColor::BrightBlue => Some((0x40, 0x9c, 0xff)),
                NamedColor::BrightMagenta => Some((0xda, 0x8e, 0xff)),
                NamedColor::BrightCyan => Some((0x70, 0xd7, 0xff)),
                NamedColor::BrightWhite => Some((0xff, 0xff, 0xff)),
                NamedColor::Cursor => None,
                NamedColor::DimForeground => None,
            }
        }
        AnsiColor::Spec(rgb) => Some((rgb.r, rgb.g, rgb.b)),
        AnsiColor::Indexed(index) => {
            if let Some(rgb) = colors[index as usize] {
                Some((rgb.r, rgb.g, rgb.b))
            } else {
                Some(indexed_to_rgb(index))
            }
        }
    }
}

/// xterm 256 色表的 16–255 号颜色。
fn indexed_to_rgb(index: u8) -> (u8, u8, u8) {
    const BASE_16: [(u8, u8, u8); 16] = [
        (0x1c, 0x1c, 0x1e),
        (0xff, 0x45, 0x3a),
        (0x32, 0xd7, 0x4d),
        (0xff, 0xd6, 0x0a),
        (0x0a, 0x84, 0xff),
        (0xbf, 0x5a, 0xf2),
        (0x64, 0xd2, 0xff),
        (0xfa, 0xfa, 0xfa),
        (0x7a, 0x7a, 0x7e),
        (0xff, 0x69, 0x61),
        (0x4c, 0xd9, 0x64),
        (0xff, 0xe6, 0x20),
        (0x40, 0x9c, 0xff),
        (0xda, 0x8e, 0xff),
        (0x70, 0xd7, 0xff),
        (0xff, 0xff, 0xff),
    ];
    if index < 16 {
        return BASE_16[index as usize];
    }
    if index < 232 {
        let value = index - 16;
        let steps = [0u8, 95, 135, 175, 215, 255];
        let r = steps[(value / 36) as usize];
        let g = steps[((value / 6) % 6) as usize];
        let b = steps[(value % 6) as usize];
        return (r, g, b);
    }
    let grey = 8 + (index - 232) * 10;
    (grey, grey, grey)
}

/// 解析 ANSI 序列后的纯文本预览（骨架辅助）。
pub fn parse_preview(bytes: &[u8], columns: usize, rows: usize) -> Vec<String> {
    let mut session = TerminalSession::new(columns, rows);
    session.feed(bytes);
    session.screen_lines()
}

#[cfg(test)]
mod tests {
    use super::{TerminalSession, parse_preview, spawn_command};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    #[test]
    fn plain_text_lands_on_first_line() {
        let mut session = TerminalSession::new(10, 3);
        session.feed(b"hi\x1b[2J\x1b[Hthere");
        assert_eq!(session.screen_lines()[0], "there");
    }

    #[test]
    fn ansi_color_sequence_is_consumed() {
        let lines = parse_preview(b"\x1b[31mred\x1b[0m", 10, 2);
        assert!(lines[0].starts_with("red"));
    }

    #[test]
    fn snapshot_preserves_cell_colors_and_flags() {
        let mut session = TerminalSession::new(10, 2);
        session.feed(b"\x1b[1;31mX\x1b[0m\x1b[44mY\x1b[0m");
        let snapshot = session.snapshot();
        let (ch_x, style_x) = snapshot.rows[0][0];
        let (ch_y, style_y) = snapshot.rows[0][1];
        assert_eq!(ch_x, 'X');
        assert!(style_x.bold());
        assert!(style_x.fg.is_some());
        assert_eq!(ch_y, 'Y');
        assert_eq!(style_y.bg, Some((0x0a, 0x84, 0xff)));
    }

    #[test]
    fn scrollback_moves_display_offset() {
        let mut session = TerminalSession::new(20, 3);
        for i in 0..10 {
            session.feed(format!("line-{i}\r\n").as_bytes());
        }
        assert!(session.history_size() >= 8);
        session.scroll_display(4);
        assert!(session.display_offset() >= 4);
        session.scroll_display(-100);
        assert_eq!(session.display_offset(), 0);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn interactive_shell_emits_prompt_after_dsr_reply() {
        for (program, args) in [
            ("cmd.exe", &[][..]),
            ("powershell.exe", &["-NoLogo", "-NoProfile"][..]),
        ] {
            let stop = Arc::new(AtomicBool::new(false));
            let mut pty = spawn_command(program, args, None, 80, 20).expect("spawn shell");
            let rx = pty.start_reader(stop.clone()).expect("start reader");
            let mut session = TerminalSession::new(80, 20);
            let deadline = Instant::now() + Duration::from_secs(8);
            while Instant::now() < deadline {
                while let Ok(bytes) = rx.try_recv() {
                    session.feed(&bytes);
                    let responses = session.take_responses();
                    if !responses.is_empty() {
                        let _ = pty.write(&responses);
                    }
                }
                if !session
                    .screen_lines()
                    .iter()
                    .all(|line| line.trim().is_empty())
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            stop.store(true, Ordering::Relaxed);
            pty.kill();
            assert!(
                session
                    .screen_lines()
                    .iter()
                    .any(|line| !line.trim().is_empty()),
                "{program} 未输出提示符"
            );
        }
    }

    #[test]
    fn pty_runs_command_and_output_reaches_terminal() {
        let stop = Arc::new(AtomicBool::new(false));
        let mut pty = spawn_command(
            if cfg!(target_os = "windows") {
                "cmd.exe"
            } else {
                "sh"
            },
            if cfg!(target_os = "windows") {
                &["/C", "echo", "hello-openstark"]
            } else {
                &["-c", "echo hello-openstark"]
            },
            None,
            80,
            20,
        )
        .expect("spawn command in pty");
        let rx = pty.start_reader(stop.clone()).expect("start reader");

        let mut session = TerminalSession::new(80, 20);
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            while let Ok(bytes) = rx.try_recv() {
                session.feed(&bytes);
                let responses = session.take_responses();
                if !responses.is_empty() {
                    let _ = pty.write(&responses);
                }
            }
            if session
                .screen_lines()
                .iter()
                .any(|l| l.contains("hello-openstark"))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        stop.store(true, Ordering::Relaxed);
        pty.kill();
        assert!(
            session
                .screen_lines()
                .iter()
                .any(|l| l.contains("hello-openstark")),
            "screen: {:?}",
            session.screen_lines()
        );
    }
}
