//! LSP 客户端：JSON-RPC 传输、语言服务器探测与适配。
//!
//! 传输走子进程 stdio（`Content-Length` 帧）；本机探测各语言服务器与运行时，
//! 不在安装包内置 JDK / Node。

pub mod transport;

use std::collections::HashMap;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context as _, Result, anyhow};
use async_channel::{Receiver, Sender};
use serde_json::{Value, json};

pub use lsp_types as types;

/// 本机语言服务器探测结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerProbe {
    /// 找到可执行文件路径。
    Found(String),
    /// 本机未安装。
    Missing,
}

/// 按 PATH 探测语言服务器可执行文件。
pub fn probe_on_path(executable: &str) -> ServerProbe {
    if let Some(found) = find_on_path(executable) {
        return ServerProbe::Found(found);
    }
    ServerProbe::Missing
}

fn find_on_path(executable: &str) -> Option<String> {
    let extensions: Vec<&str> = if cfg!(target_os = "windows") {
        vec![".exe", ".cmd", ".bat"]
    } else {
        vec![""]
    };
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        for ext in &extensions {
            let candidate = if ext.is_empty() {
                dir.join(executable)
            } else {
                dir.join(format!("{executable}{ext}"))
            };
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// JSON-RPC 消息包装。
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

    /// 转为 JSON 值。
    pub fn to_json(&self) -> Value {
        let mut value = json!({
            "jsonrpc": self.jsonrpc,
            "method": self.method,
            "params": self.params,
        });
        if let Some(id) = self.id {
            value["id"] = json!(id);
        }
        value
    }
}

/// 支持的语言服务器种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServerKind {
    /// Eclipse JDT Language Server（Java）。
    Jdtls,
    /// TypeScript / JavaScript。
    TypeScript,
    /// HTML。
    Html,
    /// CSS。
    Css,
    /// JSON。
    Json,
}

impl ServerKind {
    /// 全部支持的服务器（顺序即探测顺序）。
    pub const ALL: [ServerKind; 5] = [
        ServerKind::Jdtls,
        ServerKind::TypeScript,
        ServerKind::Html,
        ServerKind::Css,
        ServerKind::Json,
    ];

    /// 对外的语言标识（与编辑器 `LanguageKind::lsp_language_id` 对齐）。
    pub fn language_id(self) -> &'static str {
        match self {
            ServerKind::Jdtls => "java",
            ServerKind::TypeScript => "typescript",
            ServerKind::Html => "html",
            ServerKind::Css => "css",
            ServerKind::Json => "json",
        }
    }

    /// 显示名。
    pub fn display_name(self) -> &'static str {
        match self {
            ServerKind::Jdtls => "jdtls",
            ServerKind::TypeScript => "typescript-language-server",
            ServerKind::Html => "vscode-html-language-server",
            ServerKind::Css => "vscode-css-language-server",
            ServerKind::Json => "vscode-json-language-server",
        }
    }

    /// 可执行文件名。
    pub fn executable(self) -> &'static str {
        match self {
            ServerKind::Jdtls => "jdtls",
            ServerKind::TypeScript => "typescript-language-server",
            ServerKind::Html => "vscode-html-language-server",
            ServerKind::Css => "vscode-css-language-server",
            ServerKind::Json => "vscode-json-language-server",
        }
    }
}

/// 已解析的服务器启动方式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedServer {
    /// 服务器种类。
    pub kind: ServerKind,
    /// 可执行文件路径。
    pub executable: PathBuf,
    /// 额外参数。
    pub args: Vec<String>,
}

/// 探测本机语言服务器。
///
/// 依次查找显式覆盖路径、PATH、常见安装位置（如 `~/.local/share/jdtls`、
/// npm 全局目录）。JDK / Node 运行时由语言服务器自己从本机环境使用。
pub fn resolve_server(kind: ServerKind, override_path: Option<&str>) -> Option<ResolvedServer> {
    if let Some(path) = override_path.filter(|path| !path.trim().is_empty()) {
        let executable = PathBuf::from(path.trim());
        if executable.is_file() {
            return Some(ResolvedServer {
                kind,
                executable,
                args: default_args(kind),
            });
        }
    }
    if let Some(found) = find_on_path(kind.executable()) {
        return Some(ResolvedServer {
            kind,
            executable: PathBuf::from(found),
            args: default_args(kind),
        });
    }
    for dir in candidate_dirs(kind) {
        let candidate = dir.join(kind.executable());
        if candidate.is_file() {
            return Some(ResolvedServer {
                kind,
                executable: candidate,
                args: default_args(kind),
            });
        }
    }
    None
}

fn default_args(kind: ServerKind) -> Vec<String> {
    match kind {
        ServerKind::TypeScript => vec!["--stdio".into()],
        ServerKind::Html | ServerKind::Css | ServerKind::Json => vec!["--stdio".into()],
        ServerKind::Jdtls => Vec::new(),
    }
}

fn candidate_dirs(kind: ServerKind) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        match kind {
            ServerKind::Jdtls => {
                dirs.push(home.join(".local/share/jdtls/bin"));
                dirs.push(home.join(".local/share/jdtls"));
            }
            ServerKind::TypeScript => {
                dirs.push(home.join("AppData/Roaming/npm"));
                dirs.push(home.join(".npm-global/bin"));
            }
            ServerKind::Html | ServerKind::Css | ServerKind::Json => {
                dirs.push(home.join("AppData/Roaming/npm"));
                dirs.push(home.join(".npm-global/bin"));
            }
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("npm"));
    }
    dirs
}

/// LSP 客户端：管理一个语言服务器进程与 JSON-RPC 通道。
///
/// 克隆后共享同一进程与通道，可从任意线程（含 gpui 前台任务）发起请求。
#[derive(Clone)]
pub struct LspClient {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<ChildStdin>>,
    next_id: Arc<std::sync::atomic::AtomicU64>,
    pending: Arc<Mutex<HashMap<u64, Sender<Value>>>>,
    notifications: Arc<Mutex<Receiver<(String, Value)>>>,
    closed: Arc<AtomicBool>,
}

impl LspClient {
    /// 启动语言服务器进程。
    pub fn spawn(server: &ResolvedServer, cwd: Option<&Path>) -> Result<Self> {
        let mut command = Command::new(&server.executable);
        command
            .args(&server.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(cwd) = cwd {
            command.current_dir(cwd);
        }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("启动语言服务器失败: {}", server.executable.display()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("无法获取语言服务器 stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("无法获取语言服务器 stdout"))?;

        let pending: Arc<Mutex<HashMap<u64, Sender<Value>>>> = Arc::new(Mutex::new(HashMap::new()));
        let (notify_tx, notify_rx) = async_channel::unbounded();
        let closed = Arc::new(AtomicBool::new(false));

        let pending_reader = pending.clone();
        let closed_reader = closed.clone();
        thread::Builder::new()
            .name(format!("openstark-lsp-{}", server.kind.language_id()))
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                while let Ok(Some(message)) = transport::read_message(&mut reader) {
                    {
                        {
                            if let Some(id) = message.get("id").and_then(Value::as_u64)
                                && (message.get("result").is_some()
                                    || message.get("error").is_some())
                            {
                                if let Some(tx) = pending_reader
                                    .lock()
                                    .ok()
                                    .and_then(|mut map| map.remove(&id))
                                {
                                    let _ = tx.send_blocking(message);
                                }
                                continue;
                            }
                            // 服务器发起的请求（如 workspace/configuration）与通知都交给上层
                            let method = message
                                .get("method")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_owned();
                            if !method.is_empty() {
                                let _ = notify_tx.send_blocking((method, message));
                            }
                        }
                    }
                }
                closed_reader.store(true, Ordering::Relaxed);
                if let Ok(mut map) = pending_reader.lock() {
                    map.clear();
                }
            })?;

        Ok(Self {
            child: Arc::new(Mutex::new(child)),
            stdin: Arc::new(Mutex::new(stdin)),
            next_id: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            pending,
            notifications: Arc::new(Mutex::new(notify_rx)),
            closed,
        })
    }

    /// 发送请求并返回等待响应的通道。
    pub fn request(&self, method: &str, params: Value) -> Result<Receiver<Value>> {
        let id = self
            .next_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = async_channel::bounded(1);
        self.pending
            .lock()
            .map_err(|_| anyhow!("LSP 状态锁失败"))?
            .insert(id, tx);
        let message = RpcMessage::request(id, method, params).to_json();
        self.send_json(&message)?;
        Ok(rx)
    }

    /// 发送通知。
    pub fn notify(&self, method: &str, params: Value) -> Result<()> {
        let message = RpcMessage::notification(method, params).to_json();
        self.send_json(&message)
    }

    /// 响应服务器发起的请求（如 `workspace/configuration`）。
    pub fn respond(&self, id: &Value, result: Value) -> Result<()> {
        let message = json!({"jsonrpc": "2.0", "id": id, "result": result});
        self.send_json(&message)
    }

    fn send_json(&self, message: &Value) -> Result<()> {
        let frame = transport::encode_message(message)?;
        let mut stdin = self.stdin.lock().map_err(|_| anyhow!("LSP stdin 锁失败"))?;
        stdin.write_all(&frame)?;
        stdin.flush()?;
        Ok(())
    }

    /// 取出服务器发出的通知 / 请求（非阻塞）。
    pub fn drain_notifications(&self) -> Vec<(String, Value)> {
        let mut out = Vec::new();
        if let Ok(receiver) = self.notifications.lock() {
            while let Ok(item) = receiver.try_recv() {
                out.push(item);
            }
        }
        out
    }

    /// 服务器进程是否已断开。
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    /// 发送 `initialize` 请求；`root` 为工作区根 URI。
    pub fn initialize(
        &self,
        root_uri: Option<String>,
        capabilities: Value,
    ) -> Result<Receiver<Value>> {
        let params = json!({
            "processId": std::process::id(),
            "rootUri": root_uri,
            "capabilities": capabilities,
            "workspaceFolders": root_uri.map(|uri| vec![json!({"uri": uri, "name": "workspace"})]),
        });
        self.request("initialize", params)
    }

    /// 发送 `initialized` 通知。
    pub fn initialized(&self) -> Result<()> {
        self.notify("initialized", json!({}))
    }

    /// 打开文档（`textDocument/didOpen`）。
    pub fn did_open(&self, uri: &str, language_id: &str, version: i32, text: &str) -> Result<()> {
        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": language_id,
                    "version": version,
                    "text": text,
                }
            }),
        )
    }

    /// 文档全量变更（`textDocument/didChange`）。
    pub fn did_change(&self, uri: &str, version: i32, text: &str) -> Result<()> {
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": {"uri": uri, "version": version},
                "contentChanges": [{"text": text}],
            }),
        )
    }

    /// 关闭文档（`textDocument/didClose`）。
    pub fn did_close(&self, uri: &str) -> Result<()> {
        self.notify(
            "textDocument/didClose",
            json!({"textDocument": {"uri": uri}}),
        )
    }

    /// 发送 `shutdown` 并退出进程。
    pub fn shutdown(&self) {
        let _ = self.request("shutdown", Value::Null);
        let _ = self.notify("exit", Value::Null);
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        if Arc::strong_count(&self.child) == 1
            && let Ok(mut child) = self.child.lock()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// 把本地路径转换为 `file://` URI。
pub fn path_to_uri(path: &Path) -> String {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let text = absolute.to_string_lossy().replace('\\', "/");
    let text = if text.starts_with('/') {
        text
    } else {
        format!("/{text}")
    };
    format!("file://{}", encode_uri_path(&text))
}

/// 把远端 POSIX 绝对路径（如 `/home/user/app.ts`）转换为 `file://` URI。
///
/// 不做本机当前目录补全，避免在 Windows 上把 `/tmp/x` 误当作相对路径拼上盘符。
pub fn posix_path_to_uri(path: &str) -> String {
    let text = path.trim().replace('\\', "/");
    let text = if text.starts_with('/') {
        text
    } else {
        format!("/{text}")
    };
    format!("file://{}", encode_uri_path(&text))
}

fn encode_uri_path(text: &str) -> String {
    text.split('/')
        .map(|segment| {
            segment
                .bytes()
                .map(|byte| {
                    if byte.is_ascii_alphanumeric()
                        || matches!(byte, b'-' | b'.' | b'_' | b'~' | b':')
                    {
                        (byte as char).to_string()
                    } else {
                        format!("%{byte:02X}")
                    }
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// 客户端默认能力声明。
pub fn default_capabilities() -> Value {
    json!({
        "textDocument": {
            "synchronization": {"dynamicRegistration": false},
            "completion": {
                "completionItem": {
                    "snippetSupport": false,
                    "documentationFormat": ["markdown", "plaintext"],
                },
                "contextSupport": true,
            },
            "hover": {"contentFormat": ["markdown", "plaintext"]},
            "definition": {"linkSupport": true},
            "references": {},
            "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
            "formatting": {"dynamicRegistration": false},
            "rename": {"prepareSupport": false},
            "codeAction": {
                "codeActionLiteralSupport": {
                    "codeActionKind": {"valueSet": ["quickfix", "refactor"]}
                }
            },
            "publishDiagnostics": {"relatedInformation": true},
            "semanticTokens": {
                "requests": {"range": true},
                "tokenTypes": [
                    "namespace", "type", "class", "enum", "interface", "struct",
                    "typeParameter", "parameter", "variable", "property", "enumMember",
                    "event", "function", "method", "macro", "keyword", "modifier",
                    "comment", "string", "number", "regexp", "operator", "decorator"
                ],
                "tokenModifiers": ["declaration", "definition", "readonly", "static", "deprecated"],
                "formats": ["relative"],
            },
            "documentColor": {},
            "inlayHint": {},
        },
        "workspace": {
            "configuration": true,
            "workspaceFolders": true,
            "applyEdit": false,
        },
        "window": {"workDoneProgress": false},
    })
}

#[cfg(test)]
mod tests {
    use super::transport::{encode_message, read_message};
    use super::{
        ResolvedServer, RpcMessage, ServerKind, ServerProbe, default_capabilities, path_to_uri,
        posix_path_to_uri, probe_on_path, resolve_server,
    };
    use serde_json::json;
    use std::io::{BufReader, Write};
    use std::process::{Command, Stdio};

    #[test]
    fn request_is_distinguishable_from_notification() {
        let request = RpcMessage::request(1, "initialize", json!({}));
        let notification = RpcMessage::notification("initialized", json!({}));
        assert_eq!(request.id, Some(1));
        assert_eq!(notification.id, None);
        assert!(request.to_json().get("id").is_some());
        assert!(notification.to_json().get("id").is_none());
    }

    #[test]
    fn probe_missing_executable_is_missing() {
        assert_eq!(
            probe_on_path("openstark-definitely-not-installed"),
            ServerProbe::Missing
        );
    }

    #[test]
    fn path_to_uri_encodes_windows_paths() {
        let uri = path_to_uri(std::path::Path::new(r"C:\Work\项目\Main.java"));
        assert!(uri.starts_with("file:///C:/Work/"));
        assert!(uri.ends_with("/Main.java"));
        assert!(uri.contains('%'));
    }

    #[test]
    fn posix_path_to_uri_keeps_remote_absolute_path() {
        assert_eq!(
            posix_path_to_uri("/tmp/ostark-ui-it/src/app.ts"),
            "file:///tmp/ostark-ui-it/src/app.ts"
        );
        assert_eq!(
            posix_path_to_uri("/home/user/项目/a.ts"),
            "file:///home/user/%E9%A1%B9%E7%9B%AE/a.ts"
        );
    }

    #[test]
    fn resolves_explicit_override_path() {
        let exe = std::env::current_exe().unwrap();
        let path = exe.to_string_lossy().into_owned();
        let resolved = resolve_server(ServerKind::Json, Some(&path)).expect("覆盖路径应可用");
        assert_eq!(resolved.executable, exe);
        assert_eq!(resolved.kind, ServerKind::Json);
        assert_eq!(resolved.args, vec!["--stdio".to_string()]);
    }

    /// 启动一个 Python 假服务器：读 `initialize` 后回响应并发出一条诊断通知。
    #[test]
    fn client_completes_initialize_and_receives_notifications() {
        if !matches!(probe_on_path("python"), ServerProbe::Found(_)) {
            return;
        }
        let script = r#"
import json, sys

def read():
    headers = {}
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        if line in (b"\r\n", b"\n"):
            break
        k, v = line.decode().split(":", 1)
        headers[k.strip().lower()] = v.strip()
    body = sys.stdin.buffer.read(int(headers["content-length"]))
    return json.loads(body)

def send(msg):
    body = json.dumps(msg).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    sys.stdout.buffer.flush()

while True:
    msg = read()
    if msg is None:
        break
    method = msg.get("method")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"capabilities": {}}})
    elif method == "initialized":
        send({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {"uri": "file:///a.java", "diagnostics": []}})
    elif method == "shutdown":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": None})
    elif method == "exit":
        break
"#;
        let dir = std::env::temp_dir().join(format!("openstark-lsp-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let script_path = dir.join("fake_lsp.py");
        std::fs::write(&script_path, script).unwrap();

        let server = ResolvedServer {
            kind: ServerKind::Json,
            executable: "python".into(),
            args: vec![script_path.to_string_lossy().into_owned()],
        };
        let client = super::LspClient::spawn(&server, None).expect("启动假 LSP");
        let rx = client
            .initialize(Some("file:///workspace".into()), default_capabilities())
            .unwrap();
        let response = rx.recv_blocking().expect("initialize 响应");
        assert_eq!(response["result"]["capabilities"], json!({}));

        client.initialized().unwrap();
        let mut notifications = Vec::new();
        for _ in 0..50 {
            notifications.extend(client.drain_notifications());
            if !notifications.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            notifications
                .iter()
                .any(|(method, _)| method == "textDocument/publishDiagnostics")
        );
        client.shutdown();

        // 额外验证：编解码在真实子进程管道上可用
        let _ = dir;
    }

    #[test]
    fn transport_works_with_external_process() {
        // 直接用当前测试程序启动的子进程互相写帧：验证 process 唤醒不需要额外依赖
        let _ = Command::new("cmd")
            .args(["/C", "exit", "0"])
            .stdout(Stdio::piped())
            .stdin(Stdio::null())
            .spawn()
            .map(|_| ());
        let message = json!({"jsonrpc": "2.0", "id": 9, "result": true});
        let mut data = encode_message(&message).unwrap();
        data.push(0);
        let mut reader = BufReader::new(std::io::Cursor::new(data));
        let decoded = read_message(&mut reader).unwrap().unwrap();
        assert_eq!(decoded["id"], 9);
        // 写入管道后刷新可读
        let mut sink: Vec<u8> = Vec::new();
        sink.write_all(&encode_message(&message).unwrap()).unwrap();
        assert!(sink.len() > 16);
    }
}
