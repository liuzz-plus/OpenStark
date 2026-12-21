//! OpenStark 远端 agent。
//!
//! 编译为 Linux musl 静态链接，经 SSH stdio 或 wsl.exe 启动，负责远端文件、搜索、
//! LSP、终端与 Git。协议版本与应用版本一致。

use std::env;
use std::process::ExitCode;

const PROTOCOL_VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("--version") => {
            println!("openstark-agent {PROTOCOL_VERSION} protocol={PROTOCOL_VERSION}");
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") => {
            println!("openstark-agent {PROTOCOL_VERSION}");
            println!("用法: openstark-agent [--version] [--help]");
            println!("无参数时在 stdio 上运行协议循环。");
            ExitCode::SUCCESS
        }
        None => {
            eprintln!("openstark-agent: stdio 协议循环尚未实现");
            ExitCode::from(2)
        }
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
        assert_eq!(super::PROTOCOL_VERSION, env!("CARGO_PKG_VERSION"));
    }
}
