//! 本地应用与远端 `openstark-agent` 之间的 JSON Lines 协议。
//!
//! 每行一个 JSON 对象：
//! - 请求：`{"id":1,"method":"fs_read","params":{...}}`
//! - 响应：`{"id":1,"ok":true,"result":...}` 或 `{"id":1,"ok":false,"error":"..."}`
//! - 事件：`{"event":"pty_output","session":1,"data":"<base64>"}`

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 协议版本（与应用版本一致）。
pub const PROTOCOL_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 当前构建哈希（短哈希）。
pub const BUILD_HASH: &str = env!("OPENSTARK_BUILD_HASH");

/// 版本标识：`<版本>+<构建哈希>`。
pub fn version_string() -> String {
    format!("{PROTOCOL_VERSION}+{BUILD_HASH}")
}

/// 远端变更文件。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteChange {
    /// 相对路径（正斜杠）。
    pub path: String,
    /// 状态字母：A/M/D/R/C/?
    pub letter: char,
    /// 是否已暂存。
    pub staged: bool,
    /// 是否未跟踪。
    pub untracked: bool,
}

/// 远端仓库摘要。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteSnapshot {
    /// 仓库根目录。
    pub root: String,
    /// 当前分支。
    pub head_branch: Option<String>,
    /// 变更列表。
    pub changes: Vec<RemoteChange>,
}

/// 远端分支。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteBranch {
    /// 分支名（标签时为标签名）。
    pub name: String,
    /// 是否远程分支。
    pub remote: bool,
    /// 是否当前分支。
    pub is_head: bool,
    /// 是否标签。
    #[serde(default)]
    pub tag: bool,
    /// 上游引用（本地分支跟踪的远端分支）。
    #[serde(default)]
    pub upstream: Option<String>,
}

/// 远端提交摘要。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteCommit {
    /// 短哈希。
    pub id: String,
    /// 完整哈希。
    pub full_id: String,
    /// 提交说明首行。
    pub summary: String,
    /// 作者名。
    pub author: String,
    /// Unix 秒。
    pub time: i64,
    /// 父提交短哈希。
    pub parents: Vec<String>,
}

/// 远端 Diff 行。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteDiffLine {
    /// 行类型：context / added / removed / hunk。
    pub kind: String,
    /// 旧行号。
    pub old_lineno: Option<u32>,
    /// 新行号。
    pub new_lineno: Option<u32>,
    /// 行内容。
    pub content: String,
}

/// 远端文件 Diff。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteFileDiff {
    /// 相对路径。
    pub path: String,
    /// 新增行数。
    pub additions: usize,
    /// 删除行数。
    pub deletions: usize,
    /// 差异行。
    pub lines: Vec<RemoteDiffLine>,
    /// 旧版本（HEAD）完整文本。
    #[serde(default)]
    pub old_text: Option<String>,
    /// 新版本（工作区）完整文本。
    #[serde(default)]
    pub new_text: Option<String>,
    /// 旧版本（HEAD）短哈希。
    #[serde(default)]
    pub head_id: Option<String>,
}

/// 远端 Stash 条目。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteStash {
    /// 序号（0 为最新）。
    pub index: usize,
    /// 说明。
    pub message: String,
}

/// 远端搜索命中。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteHit {
    /// 文件路径。
    pub path: String,
    /// 行号（1 起）。
    pub line_number: u64,
    /// 整行文本。
    pub line: String,
    /// 行内命中区间（UTF-8 字节范围，`[start, end]` 对）。
    #[serde(default)]
    pub ranges: Vec<(usize, usize)>,
}

/// 远端目录项。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteEntry {
    /// 名称。
    pub name: String,
    /// 相对路径（正斜杠）。
    pub relative: String,
    /// 是否目录。
    pub is_dir: bool,
}

/// 构造请求行。
pub fn request_line(id: u64, method: &str, params: Value) -> String {
    let mut line = serde_json::json!({"id": id, "method": method, "params": params});
    line["id"] = serde_json::json!(id);
    format!("{line}\n")
}

/// 解析失败时返回的错误响应。
pub fn error_response(id: u64, message: &str) -> Value {
    serde_json::json!({"id": id, "ok": false, "error": message})
}

/// 成功响应。
pub fn ok_response(id: u64, result: Value) -> Value {
    serde_json::json!({"id": id, "ok": true, "result": result})
}
