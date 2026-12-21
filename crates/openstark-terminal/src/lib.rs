//! 终端核心：VT 解析（alacritty_terminal）与 PTY（portable-pty）。
//!
//! 阶段 0 验证渲染所需的最小状态；UI 由 gpui 自绘。

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::{Config, Term as AlacrittyTerm};
use alacritty_terminal::vte::ansi::Processor;
use portable_pty::{CommandBuilder, PtySize, native_pty_system};

/// 已启动的 PTY 会话：主端读写句柄与子进程。
pub struct PtySession {
    /// PTY 主端（读取子进程输出、写入输入、调整尺寸）。
    pub master: Box<dyn portable_pty::MasterPty + Send>,
    /// 子进程句柄。
    pub child: Box<dyn portable_pty::Child + Send + Sync>,
}

/// 在 PTY 中启动 shell（Windows 为 ConPTY，默认 `powershell.exe`）。
///
/// 仅创建进程与 PTY 通道，输出读取与 VT 解析由调用方接入 [`TerminalSession`]。
pub fn spawn_shell(
    columns: u16,
    rows: u16,
    cwd: Option<&std::path::Path>,
) -> anyhow::Result<PtySession> {
    let pty_system = native_pty_system();
    let pair = pty_system.openpty(PtySize {
        rows: rows.max(1),
        cols: columns.max(2),
        pixel_width: 0,
        pixel_height: 0,
    })?;

    let program = if cfg!(target_os = "windows") {
        "powershell.exe"
    } else {
        "sh"
    };
    let mut command = CommandBuilder::new(program);
    if let Some(dir) = cwd {
        command.cwd(dir);
    }
    let child = pair.slave.spawn_command(command)?;
    drop(pair.slave);

    Ok(PtySession {
        master: pair.master,
        child,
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

/// 无 PTY 的纯解析终端，用于渲染验证与单元测试。
pub struct TerminalSession {
    term: AlacrittyTerm<VoidListener>,
    processor: Processor,
    size: TermSize,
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
        }
    }

    /// 当前尺寸。
    pub fn size(&self) -> TermSize {
        self.size
    }

    /// 向终端输入原始字节并完成 VT 解析。
    pub fn feed(&mut self, bytes: &[u8]) {
        self.processor.advance(&mut self.term, bytes);
    }

    /// 读取可见屏幕的纯文本行。
    pub fn screen_lines(&self) -> Vec<String> {
        let grid = self.term.grid();
        let mut lines = Vec::with_capacity(self.size.screen_lines);
        for line in 0..self.size.screen_lines {
            let mut text = String::new();
            for column in 0..self.size.columns {
                let cell = &grid[line_point(line, column)];
                text.push(cell.c);
            }
            lines.push(text.trim_end().to_owned());
        }
        lines
    }

    /// 调整终端尺寸。
    pub fn resize(&mut self, columns: usize, screen_lines: usize) {
        self.size = TermSize {
            columns: columns.max(2),
            screen_lines: screen_lines.max(1),
        };
        self.term.resize(self.size);
    }
}

fn line_point(line: usize, column: usize) -> alacritty_terminal::index::Point {
    alacritty_terminal::index::Point::new(
        alacritty_terminal::index::Line(line as i32),
        alacritty_terminal::index::Column(column),
    )
}

/// 解析 ANSI 序列后的纯文本预览（骨架辅助）。
pub fn parse_preview(bytes: &[u8], columns: usize, rows: usize) -> Vec<String> {
    let mut session = TerminalSession::new(columns, rows);
    session.feed(bytes);
    session.screen_lines()
}

#[cfg(test)]
mod tests {
    use super::{TerminalSession, parse_preview};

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
}
