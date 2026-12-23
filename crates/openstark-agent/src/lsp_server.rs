//! 远端语言服务器托管：按种类启动本机语言服务器并转发 LSP 消息。

use std::collections::HashMap;
use std::io::Write;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use openstark_lsp::{ServerKind, resolve_server};

type Emit = Arc<dyn Fn(String) + Send + Sync>;

struct LspProcess {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
}

/// 远端 LSP 进程表。
#[derive(Default)]
pub struct LspManager {
    next_id: Mutex<u64>,
    processes: Mutex<HashMap<u64, LspProcess>>,
}

impl LspManager {
    /// 新建管理器。
    pub fn new() -> Self {
        Self {
            next_id: Mutex::new(1),
            processes: Mutex::new(HashMap::new()),
        }
    }

    /// 启动语言服务器并返回 id。
    ///
    /// `preferred_id` 非 0 时使用调用方分配的 server id，便于客户端先注册事件路由。
    pub fn start(
        &self,
        preferred_id: Option<u64>,
        kind_name: &str,
        cwd: Option<&str>,
        override_path: Option<&str>,
        emit: Emit,
    ) -> Result<u64, String> {
        let kind = parse_kind(kind_name).ok_or_else(|| format!("未知语言: {kind_name}"))?;
        let server = resolve_server(kind, override_path)
            .ok_or_else(|| format!("未在远端检测到语言服务器: {}", kind.executable()))?;
        let mut command = Command::new(&server.executable);
        command
            .args(&server.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(dir) = cwd {
            command.current_dir(dir);
        }
        let mut child = command
            .spawn()
            .map_err(|err| format!("启动语言服务器失败: {err}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "无法获取语言服务器 stdin".to_owned())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "无法获取语言服务器 stdout".to_owned())?;
        let stdin = Arc::new(Mutex::new(stdin));
        let id = match preferred_id.filter(|id| *id != 0) {
            Some(id) => {
                let mut next = self.next_id.lock().map_err(|_| "LSP 锁失败".to_owned())?;
                if *next <= id {
                    *next = id + 1;
                }
                id
            }
            None => {
                let mut next = self.next_id.lock().map_err(|_| "LSP 锁失败".to_owned())?;
                let id = *next;
                *next += 1;
                id
            }
        };
        self.processes
            .lock()
            .map_err(|_| "LSP 锁失败".to_owned())?
            .insert(id, LspProcess { child, stdin });

        // 语言服务器进程启动后由客户端发送 initialize / initialized 握手
        thread::Builder::new()
            .name(format!("agent-lsp-{id}"))
            .spawn(move || {
                let mut reader = std::io::BufReader::new(stdout);
                while let Ok(Some(message)) = openstark_lsp::transport::read_message(&mut reader) {
                    let line = serde_json::json!({
                        "event": "lsp_message",
                        "server": id,
                        "message": message,
                    });
                    if let Ok(text) = serde_json::to_string(&line) {
                        emit(format!("{text}\n"));
                    }
                }
            })
            .map_err(|err| format!("启动 LSP 读取线程失败: {err}"))?;
        Ok(id)
    }

    /// 向语言服务器发送一条 JSON-RPC 消息。
    pub fn send(&self, id: u64, message: &serde_json::Value) -> Result<(), String> {
        let frame = openstark_lsp::transport::encode_message(message)
            .map_err(|err| format!("编码 LSP 消息失败: {err}"))?;
        let processes = self.processes.lock().map_err(|_| "LSP 锁失败".to_owned())?;
        let process = processes
            .get(&id)
            .ok_or_else(|| format!("LSP 会话不存在: {id}"))?;
        let mut stdin = process
            .stdin
            .lock()
            .map_err(|_| "LSP stdin 锁失败".to_owned())?;
        stdin
            .write_all(&frame)
            .and_then(|_| stdin.flush())
            .map_err(|err| format!("写入语言服务器失败: {err}"))
    }

    /// 关闭语言服务器。
    pub fn stop(&self, id: u64) -> Result<(), String> {
        if let Some(mut process) = self
            .processes
            .lock()
            .map_err(|_| "LSP 锁失败".to_owned())?
            .remove(&id)
        {
            let _ = process.child.kill();
            let _ = process.child.wait();
        }
        Ok(())
    }

    /// 关闭全部。
    pub fn stop_all(&self) {
        if let Ok(mut processes) = self.processes.lock() {
            for (_, mut process) in processes.drain() {
                let _ = process.child.kill();
            }
        }
    }
}

fn parse_kind(name: &str) -> Option<ServerKind> {
    match name {
        "java" | "jdtls" => Some(ServerKind::Jdtls),
        "typescript" | "javascript" => Some(ServerKind::TypeScript),
        "html" => Some(ServerKind::Html),
        "css" => Some(ServerKind::Css),
        "json" => Some(ServerKind::Json),
        _ => None,
    }
}
