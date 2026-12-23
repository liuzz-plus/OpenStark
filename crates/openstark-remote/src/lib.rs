//! `openstark-remote`：本地应用到远端 `openstark-agent` 的客户端与协议。
//!
//! - 协议：逐行 JSON（请求/响应/事件）；`protocol` 模块定义共享数据结构。
//! - 传输：`client` 管理 agent 子进程的 stdin/stdout（WSL 经 `wsl.exe`，SSH 经 `ssh.exe`）。
//! - 部署：`deploy` 负责版本校验、gzip 压缩上传、sha256 校验与 chmod +x。
//! - 连接配置：`config` 持久化到 `<data>/config/remote.toml`。

pub mod client;
pub mod config;
pub mod connect;
pub mod deploy;
pub mod protocol;

pub use client::{RemoteAgent, RemoteHandle};
pub use config::{RemoteConfig, RemoteConnection, RemoteKind};
pub use connect::{connect, prepare_agent};
pub use deploy::{compress, local_agent_path, run_ssh, run_wsl, sha256_hex, upload_agent};
