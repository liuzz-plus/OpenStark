//! 远端 agent 协议常量与共享类型（与本地 `openstark-remote` 的 protocol 保持一致）。

pub use openstark_remote::protocol::*;

/// 版本与构建哈希常量（来自本 crate 的 build.rs）。
pub const AGENT_BUILD_HASH: &str = env!("OPENSTARK_BUILD_HASH");
