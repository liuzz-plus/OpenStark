//! 远端 agent 客户端：启动 stdio 进程、发送请求、接收事件。

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context as _, Result, anyhow};
use async_channel::{Receiver, Sender};
use base64::Engine as _;
use serde_json::{Value, json};

use crate::config::{RemoteConnection, RemoteKind};
use crate::protocol;

/// 远端事件。
#[derive(Debug, Clone)]
pub enum RemoteEvent {
    /// PTY 输出（已 base64 解码为原始字节）。
    PtyOutput {
        /// 会话 id。
        session: u64,
        /// 输出字节。
        data: Vec<u8>,
    },
    /// agent 主动通知（如 root_changed）。
    Notice {
        /// 事件名。
        event: String,
        /// 参数。
        params: Value,
    },
}

/// 客户端的可克隆句柄。
#[derive(Clone)]
pub struct RemoteHandle {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<ChildStdin>>,
    next_id: Arc<AtomicU64>,
    pending: Arc<Mutex<HashMap<u64, Sender<Value>>>>,
    events: Arc<Mutex<Receiver<RemoteEvent>>>,
    /// 远端 LSP 消息路由：server id -> 消息投递通道。
    lsp: Arc<Mutex<HashMap<u64, Sender<Value>>>>,
    /// 远端 PTY 输出路由：session id -> 原始字节通道。
    pty: Arc<Mutex<HashMap<u64, Sender<Vec<u8>>>>>,
    closed: Arc<AtomicBool>,
}

/// 远端 agent 客户端构造器。
pub struct RemoteAgent;

impl RemoteAgent {
    /// 按连接配置启动远端 agent 进程。
    ///
    /// - WSL：`wsl.exe -d <distro> -- bash -lc "<command>"`
    /// - SSH：`ssh.exe -p <port> <host> "<command>"`
    pub fn spawn(connection: &RemoteConnection, remote_command: &str) -> Result<RemoteHandle> {
        let mut command = match connection.kind {
            RemoteKind::Wsl => {
                let mut cmd = Command::new("wsl.exe");
                if !connection.host.trim().is_empty() {
                    cmd.args(["-d", connection.host.trim()]);
                }
                cmd.args(["--", "bash", "-lc", remote_command]);
                cmd
            }
            RemoteKind::Ssh => {
                let mut cmd = Command::new("ssh.exe");
                cmd.args([
                    "-T",
                    "-o",
                    "BatchMode=yes",
                    "-o",
                    "ConnectTimeout=10",
                    "-o",
                    "StrictHostKeyChecking=accept-new",
                ]);
                if connection.port > 0 {
                    cmd.args(["-p", &connection.port.to_string()]);
                }
                if !connection.identity.trim().is_empty() {
                    cmd.args(["-i", connection.identity.trim(), "-o", "IdentitiesOnly=yes"]);
                }
                cmd.args([connection.host.trim(), remote_command]);
                cmd
            }
        };
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("启动远端连接失败: {}", connection.host))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("无法获取远端 stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("无法获取远端 stdout"))?;
        Ok(spawn_reader(child, stdin, stdout))
    }

    /// 以自定义命令启动（供测试：直接运行本地进程或脚本）。
    pub fn spawn_command(program: &str, args: &[&str]) -> Result<RemoteHandle> {
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command
            .spawn()
            .with_context(|| format!("启动进程失败: {program}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("无法获取 stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("无法获取 stdout"))?;
        Ok(spawn_reader(child, stdin, stdout))
    }
}

fn spawn_reader(
    child: Child,
    stdin: ChildStdin,
    stdout: std::process::ChildStdout,
) -> RemoteHandle {
    let pending: Arc<Mutex<HashMap<u64, Sender<Value>>>> = Arc::new(Mutex::new(HashMap::new()));
    let lsp: Arc<Mutex<HashMap<u64, Sender<Value>>>> = Arc::new(Mutex::new(HashMap::new()));
    let pty: Arc<Mutex<HashMap<u64, Sender<Vec<u8>>>>> = Arc::new(Mutex::new(HashMap::new()));
    let (event_tx, event_rx) = async_channel::unbounded();
    let closed = Arc::new(AtomicBool::new(false));
    let pending_reader = pending.clone();
    let lsp_reader = lsp.clone();
    let pty_reader = pty.clone();
    let closed_reader = closed.clone();
    thread::Builder::new()
        .name("openstark-remote-reader".into())
        .spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else {
                    break;
                };
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(message) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                if let Some(event) = message.get("event").and_then(Value::as_str) {
                    let event = event.to_owned();
                    if event == "pty_output" {
                        let session = message.get("session").and_then(Value::as_u64).unwrap_or(0);
                        let data = message
                            .get("data")
                            .and_then(Value::as_str)
                            .and_then(|text| {
                                base64::engine::general_purpose::STANDARD.decode(text).ok()
                            })
                            .unwrap_or_default();
                        if let Some(tx) = pty_reader
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&session).cloned())
                        {
                            let _ = tx.send_blocking(data);
                        } else {
                            let _ =
                                event_tx.send_blocking(RemoteEvent::PtyOutput { session, data });
                        }
                    } else if event == "lsp_message" {
                        let server = message.get("server").and_then(Value::as_u64).unwrap_or(0);
                        let inner = message.get("message").cloned().unwrap_or(Value::Null);
                        if let Some(tx) = lsp_reader
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&server).cloned())
                        {
                            let _ = tx.send_blocking(inner);
                        }
                    } else {
                        let _ = event_tx.send_blocking(RemoteEvent::Notice {
                            event,
                            params: message,
                        });
                    }
                    continue;
                }
                if let Some(id) = message.get("id").and_then(Value::as_u64)
                    && let Some(tx) = pending_reader
                        .lock()
                        .ok()
                        .and_then(|mut map| map.remove(&id))
                {
                    let _ = tx.send_blocking(message);
                }
            }
            closed_reader.store(true, Ordering::Relaxed);
            if let Ok(mut map) = pending_reader.lock() {
                map.clear();
            }
            if let Ok(mut map) = lsp_reader.lock() {
                map.clear();
            }
            if let Ok(mut map) = pty_reader.lock() {
                map.clear();
            }
        })
        .ok();
    RemoteHandle {
        child: Arc::new(Mutex::new(child)),
        stdin: Arc::new(Mutex::new(stdin)),
        next_id: Arc::new(AtomicU64::new(1)),
        pending,
        events: Arc::new(Mutex::new(event_rx)),
        lsp,
        pty,
        closed,
    }
}

impl RemoteHandle {
    /// 发送阻塞式请求（在调用线程等待响应；应在后台线程调用）。
    pub fn call(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = async_channel::bounded(1);
        self.pending
            .lock()
            .map_err(|_| anyhow!("远端状态锁失败"))?
            .insert(id, tx);
        let line = protocol::request_line(id, method, params);
        {
            let mut stdin = self
                .stdin
                .lock()
                .map_err(|_| anyhow!("远端 stdin 锁失败"))?;
            stdin.write_all(line.as_bytes())?;
            stdin.flush()?;
        }
        let response = rx.recv_blocking().map_err(|_| anyhow!("远端连接已关闭"))?;
        if response.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(response.get("result").cloned().unwrap_or(Value::Null))
        } else {
            let message = response
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("未知远端错误");
            anyhow::bail!("{message}")
        }
    }

    /// 用指定 id 发送请求并等待响应（供需要提前知道任务 id 的异步搜索使用）。
    pub fn call_with_id(&self, id: u64, method: &str, params: Value) -> Result<Value> {
        let (tx, rx) = async_channel::bounded(1);
        self.pending
            .lock()
            .map_err(|_| anyhow!("远端状态锁失败"))?
            .insert(id, tx);
        let line = protocol::request_line(id, method, params);
        {
            let mut stdin = self
                .stdin
                .lock()
                .map_err(|_| anyhow!("远端 stdin 锁失败"))?;
            stdin.write_all(line.as_bytes())?;
            stdin.flush()?;
        }
        let response = rx.recv_blocking().map_err(|_| anyhow!("远端连接已关闭"))?;
        if response.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(response.get("result").cloned().unwrap_or(Value::Null))
        } else {
            let message = response
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("未知远端错误");
            anyhow::bail!("{message}")
        }
    }

    /// 发送请求但不等待响应（用于 pty_write 等高频调用，避免 UI 阻塞）。
    pub fn post(&self, method: &str, params: Value) -> Result<()> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let line = protocol::request_line(id, method, params);
        let mut stdin = self
            .stdin
            .lock()
            .map_err(|_| anyhow!("远端 stdin 锁失败"))?;
        stdin.write_all(line.as_bytes())?;
        stdin.flush()?;
        Ok(())
    }

    /// 事件通道（克隆）。
    pub fn events(&self) -> Receiver<RemoteEvent> {
        self.events
            .lock()
            .map(|receiver| receiver.clone())
            .expect("远端事件锁失败")
    }

    /// 是否已断开。
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    /// 关闭连接。
    pub fn close(&self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// 打开远端 PTY 会话，返回会话 id。`session` 非 0 时请求 agent 使用该 id。
    pub fn pty_open(
        &self,
        root: &str,
        columns: u16,
        rows: u16,
        session: Option<u64>,
    ) -> Result<u64> {
        let mut params = json!({"root": root, "columns": columns, "rows": rows});
        if let Some(session) = session {
            params["session"] = json!(session);
        }
        let value = self.call("pty_open", params)?;
        value
            .get("session")
            .and_then(Value::as_u64)
            .ok_or_else(|| anyhow!("pty_open 响应缺少 session"))
    }

    /// 向远端 PTY 写入输入（post，不等待响应）。
    pub fn pty_write(&self, session: u64, data: &[u8]) -> Result<()> {
        let encoded = base64::engine::general_purpose::STANDARD.encode(data);
        self.post("pty_write", json!({"session": session, "data": encoded}))
    }

    /// 调整远端 PTY 尺寸（post）。
    pub fn pty_resize(&self, session: u64, columns: u16, rows: u16) -> Result<()> {
        self.post(
            "pty_resize",
            json!({"session": session, "columns": columns, "rows": rows}),
        )
    }

    /// 关闭远端 PTY（post）。
    pub fn pty_close(&self, session: u64) -> Result<()> {
        self.post("pty_close", json!({"session": session}))
    }

    /// 启动远端语言服务器，返回 server id。
    pub fn lsp_start(&self, root: &str, language: &str, server: Option<u64>) -> Result<u64> {
        let mut params = json!({"root": root, "language": language});
        if let Some(server) = server {
            params["server"] = json!(server);
        }
        let value = self.call("lsp_start", params)?;
        value
            .get("server")
            .and_then(Value::as_u64)
            .ok_or_else(|| anyhow!("lsp_start 响应缺少 server"))
    }

    /// 向远端语言服务器发送 JSON-RPC 消息（post）。
    pub fn lsp_send(&self, server: u64, message: &Value) -> Result<()> {
        self.post("lsp_send", json!({"server": server, "message": message}))
    }

    /// 停止远端语言服务器（post）。
    pub fn lsp_stop(&self, server: u64) -> Result<()> {
        self.post("lsp_stop", json!({"server": server}))
    }

    /// 注册远端 LSP 消息路由：返回 (server id 预分配请求需要通过 `lsp_start(Some(id))`, 接收通道)。
    ///
    /// 调用方先用 `allocate_lsp_id` 取得 id，注册通道，再调用 `lsp_start(..., Some(id))`。
    pub fn register_lsp(&self, server: u64) -> Receiver<Value> {
        let (tx, rx) = async_channel::unbounded();
        if let Ok(mut map) = self.lsp.lock() {
            map.insert(server, tx);
        }
        rx
    }

    /// 注销 LSP 路由。
    pub fn unregister_lsp(&self, server: u64) {
        if let Ok(mut map) = self.lsp.lock() {
            map.remove(&server);
        }
    }

    /// 注册 PTY 输出路由：返回从 agent 接收原始输出的通道。
    pub fn register_pty(&self, session: u64) -> Receiver<Vec<u8>> {
        let (tx, rx) = async_channel::unbounded();
        if let Ok(mut map) = self.pty.lock() {
            map.insert(session, tx);
        }
        rx
    }

    /// 注销 PTY 输出路由。
    pub fn unregister_pty(&self, session: u64) {
        if let Ok(mut map) = self.pty.lock() {
            map.remove(&session);
        }
    }

    /// 分配下一个 LSP server id（在客户端侧，避免与 agent 侧自动分配冲突）。
    pub fn allocate_session_id(&self) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        // 与 request id 共用计数器，保证 id 唯一且单调
        id.max(1)
    }

    /// 当前是否已有事件通道（测试用）。
    pub fn event_receiver(&self) -> Receiver<RemoteEvent> {
        self.events()
    }

    /// 版本校验：`ping` 返回的 `version_string` 与本地一致。
    pub fn check_version(&self, expected: &str) -> Result<()> {
        let value = self.call("ping", json!({}))?;
        let actual = value
            .get("version_string")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if actual != expected {
            anyhow::bail!("远端 agent 版本不匹配：期望 {expected}，实际 {actual}");
        }
        Ok(())
    }
}

impl Drop for RemoteHandle {
    fn drop(&mut self) {
        if Arc::strong_count(&self.child) == 1
            && let Ok(mut child) = self.child.lock()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// 远端工作区命令封装：把 `RemoteHandle` 的调用包成带 `root` 的方法。
#[derive(Clone)]
pub struct RemoteWorkspace {
    /// 连接配置。
    pub connection: RemoteConnection,
    /// 客户端句柄。
    pub handle: RemoteHandle,
}

impl RemoteWorkspace {
    /// 创建封装。
    pub fn new(connection: RemoteConnection, handle: RemoteHandle) -> Self {
        Self { connection, handle }
    }

    /// 远端根目录。
    pub fn root(&self) -> &Path {
        Path::new(&self.connection.path)
    }

    /// 设置远端工作区根目录。
    pub fn set_root(&self) -> Result<Value> {
        self.handle
            .call("set_root", json!({ "root": self.connection.path }))
    }

    /// 读取文件。
    pub fn read_file(&self, relative: &str) -> Result<String> {
        let value = self.handle.call(
            "fs_read",
            json!({ "root": self.connection.path, "path": relative }),
        )?;
        Ok(value
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned())
    }

    /// 写入文件。
    pub fn write_file(&self, relative: &str, text: &str) -> Result<()> {
        self.handle.call(
            "fs_write",
            json!({ "root": self.connection.path, "path": relative, "text": text }),
        )?;
        Ok(())
    }

    /// 新建文件。
    pub fn create_file(&self, relative: &str) -> Result<()> {
        self.handle.call(
            "fs_create",
            json!({ "root": self.connection.path, "path": relative }),
        )?;
        Ok(())
    }

    /// 新建文件夹。
    pub fn create_dir(&self, relative: &str) -> Result<()> {
        self.handle.call(
            "fs_create_dir",
            json!({ "root": self.connection.path, "path": relative }),
        )?;
        Ok(())
    }

    /// 重命名。
    pub fn rename(&self, from: &str, to: &str) -> Result<()> {
        self.handle.call(
            "fs_rename",
            json!({ "root": self.connection.path, "from": from, "to": to }),
        )?;
        Ok(())
    }

    /// 删除。
    pub fn delete(&self, relative: &str) -> Result<()> {
        self.handle.call(
            "fs_delete",
            json!({ "root": self.connection.path, "path": relative }),
        )?;
        Ok(())
    }

    /// 读取目录。
    pub fn list_dir(&self, relative: &str) -> Result<Vec<protocol::RemoteEntry>> {
        let value = self.handle.call(
            "fs_list",
            json!({ "root": self.connection.path, "path": relative }),
        )?;
        Ok(serde_json::from_value(value).unwrap_or_default())
    }

    /// 异步搜索：发起请求后立即返回任务 id，调用方通过 `search_cancel` 取消，
    /// 结果仍从 `handle.call` 的响应中读取（需要在单独的线程里调用 `search_async`）。
    pub fn search_request_id(&self) -> u64 {
        self.handle.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// 向 agent 发送取消搜索请求（`task` 为 0 时取消全部）。
    pub fn search_cancel(&self, task: u64) -> Result<()> {
        self.handle.post("search_cancel", json!({ "task": task }))
    }

    /// 批量替换（远端执行），返回 (文件数, 替换总数)。
    ///
    /// `options` 为搜索选项 JSON（字段：case_sensitive / regex / whole_word / include / exclude / directories）。
    pub fn replace_all(
        &self,
        pattern: &str,
        replacement: &str,
        options: Value,
    ) -> Result<(usize, usize)> {
        let mut params = json!({
            "root": self.connection.path,
            "pattern": pattern,
            "replacement": replacement,
        });
        if let (Some(target), Some(extra)) = (params.as_object_mut(), options.as_object()) {
            for (key, value) in extra {
                target.insert(key.clone(), value.clone());
            }
        }
        let value = self.handle.call("search_replace", params)?;
        let files = value.get("files").and_then(Value::as_u64).unwrap_or(0) as usize;
        let total = value.get("total").and_then(Value::as_u64).unwrap_or(0) as usize;
        Ok((files, total))
    }

    /// 启动远端文件监听（监听根目录变化，变化通过 `fs_changed` 事件通知）。
    pub fn watch(&self) -> Result<()> {
        self.handle
            .call("fs_watch", json!({ "root": self.connection.path }))?;
        Ok(())
    }

    /// 停止远端文件监听。
    pub fn unwatch(&self) -> Result<()> {
        self.handle.post("fs_unwatch", json!({}))?;
        Ok(())
    }

    /// 列出全部文件（相对路径）。
    pub fn walk(&self) -> Result<Vec<String>> {
        let value = self
            .handle
            .call("fs_walk", json!({ "root": self.connection.path }))?;
        Ok(value
            .get("files")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default())
    }
}
