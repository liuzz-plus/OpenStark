//! OpenStark 远端 agent。
//!
//! 编译为 Linux musl 静态链接，经 SSH stdio 或 wsl.exe 启动，负责远端文件、搜索、
//! Git 与 PTY 终端。协议为逐行 JSON（见 `protocol.rs`），不走网络端口。
//!
//! 子命令：
//! - `--version`：输出协议版本与构建哈希
//! - `--stdio` 或无参数：在 stdin/stdout 上运行协议循环

mod git_ops;
mod lsp_server;
mod protocol;
mod pty;
mod server;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--version") => {
            println!(
                "openstark-agent {} protocol={} hash={}",
                protocol::version_string(),
                protocol::PROTOCOL_VERSION,
                protocol::AGENT_BUILD_HASH
            );
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") => {
            println!("openstark-agent {}", env!("CARGO_PKG_VERSION"));
            println!("用法: openstark-agent [--version] [--stdio] [--help]");
            println!("无参数或 --stdio 时在 stdio 上运行协议循环。");
            ExitCode::SUCCESS
        }
        Some("--stdio") | None => match server::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("openstark-agent 错误: {err:#}");
                ExitCode::from(1)
            }
        },
        Some(other) => {
            eprintln!("openstark-agent: 未知参数 {other}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_matches_package() {
        assert_eq!(super::protocol::PROTOCOL_VERSION, env!("CARGO_PKG_VERSION"));
        assert!(!super::protocol::AGENT_BUILD_HASH.is_empty());
    }
}
