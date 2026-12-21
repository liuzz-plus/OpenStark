//! LSP 客户端骨架。
//!
//! 阶段 1 补齐 JSON-RPC 传输与语言服务器适配；当前提供协议类型与探测占位。

use serde_json::Value;

pub use lsp_types as types;

/// 本机语言服务器探测结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerProbe {
    /// 找到可执行文件路径。
    Found(String),
    /// 本机未安装。
    Missing,
}

/// 按 PATH 探测语言服务器可执行文件（骨架实现，仅解析 PATH）。
pub fn probe_on_path(executable: &str) -> ServerProbe {
    let Some(paths) = std::env::var_os("PATH") else {
        return ServerProbe::Missing;
    };
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(executable);
        if candidate.is_file() {
            return ServerProbe::Found(candidate.to_string_lossy().into_owned());
        }
    }
    ServerProbe::Missing
}

/// JSON-RPC 消息包装，供后续传输层编解码。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcMessage {
    /// JSON-RPC 版本，固定 `2.0`。
    pub jsonrpc: &'static str,
    /// 请求 ID；通知为 `None`。
    pub id: Option<u64>,
    /// 方法名。
    pub method: String,
    /// 参数。
    pub params: Value,
}

impl RpcMessage {
    /// 构造请求。
    pub fn request(id: u64, method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id: Some(id),
            method: method.into(),
            params,
        }
    }

    /// 构造通知。
    pub fn notification(method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id: None,
            method: method.into(),
            params,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RpcMessage, ServerProbe, probe_on_path};
    use serde_json::json;

    #[test]
    fn request_is_distinguishable_from_notification() {
        let request = RpcMessage::request(1, "initialize", json!({}));
        let notification = RpcMessage::notification("initialized", json!({}));
        assert_eq!(request.id, Some(1));
        assert_eq!(notification.id, None);
    }

    #[test]
    fn probe_missing_executable_is_missing() {
        assert_eq!(
            probe_on_path("openstark-definitely-not-installed"),
            ServerProbe::Missing
        );
    }
}
