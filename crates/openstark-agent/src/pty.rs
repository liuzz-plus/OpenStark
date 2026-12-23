//! 远端 PTY 终端会话：启动 shell 并把输出经事件发送给本地应用。

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::thread;

use base64::Engine as _;
use portable_pty::{CommandBuilder, PtySize, native_pty_system};

/// 单个 PTY 会话的写句柄与尺寸。
struct SessionHandle {
    writer: Box<dyn Write + Send>,
    master: Box<dyn portable_pty::MasterPty + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
}

/// 远端终端管理器。
#[derive(Default)]
pub struct PtyManager {
    sessions: Arc<Mutex<HashMap<u64, SessionHandle>>>,
    next_id: Arc<Mutex<u64>>,
}

impl PtyManager {
    /// 新建管理器。
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
            next_id: Arc::new(Mutex::new(1)),
        }
    }

    /// 打开一个 PTY 会话，输出通过 `emit` 回调推送（事件行 JSON）。
    ///
    /// `preferred_id` 非 0 时使用调用方分配的会话 id，便于客户端在收到响应前先注册事件通道。
    pub fn open(
        &self,
        preferred_id: Option<u64>,
        cwd: Option<&str>,
        columns: u16,
        rows: u16,
        emit: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<u64, String> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.max(1),
                cols: columns.max(2),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| format!("打开 PTY 失败: {err}"))?;

        let mut command = CommandBuilder::new(if cfg!(target_os = "windows") {
            "powershell.exe"
        } else {
            "sh"
        });
        if let Some(dir) = cwd {
            command.cwd(dir);
        }
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|err| format!("启动 shell 失败: {err}"))?;
        drop(pair.slave);
        let writer = pair
            .master
            .take_writer()
            .map_err(|err| format!("获取 PTY 写入端失败: {err}"))?;
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|err| format!("获取 PTY 读取端失败: {err}"))?;

        let id = match preferred_id.filter(|id| *id != 0) {
            Some(id) => {
                let mut next = self.next_id.lock().map_err(|_| "PTY 锁失败".to_owned())?;
                if *next <= id {
                    *next = id + 1;
                }
                id
            }
            None => {
                let mut next = self.next_id.lock().map_err(|_| "PTY 锁失败".to_owned())?;
                let id = *next;
                *next += 1;
                id
            }
        };

        self.sessions
            .lock()
            .map_err(|_| "PTY 锁失败".to_owned())?
            .insert(
                id,
                SessionHandle {
                    writer,
                    master: pair.master,
                    child,
                },
            );

        let emit_id = id;
        thread::Builder::new()
            .name(format!("agent-pty-{id}"))
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let data = base64::engine::general_purpose::STANDARD.encode(&buf[..n]);
                            let event = serde_json::json!({
                                "event": "pty_output",
                                "session": emit_id,
                                "data": data,
                            });
                            emit(format!("{event}\n"));
                        }
                    }
                }
            })
            .map_err(|err| format!("启动 PTY 读取线程失败: {err}"))?;

        Ok(id)
    }

    /// 写入输入。
    pub fn write(&self, id: u64, data: &[u8]) -> Result<(), String> {
        let mut sessions = self.sessions.lock().map_err(|_| "PTY 锁失败".to_owned())?;
        let handle = sessions
            .get_mut(&id)
            .ok_or_else(|| format!("会话不存在: {id}"))?;
        handle
            .writer
            .write_all(data)
            .and_then(|_| handle.writer.flush())
            .map_err(|err| format!("写入 PTY 失败: {err}"))
    }

    /// 调整尺寸。
    pub fn resize(&self, id: u64, columns: u16, rows: u16) -> Result<(), String> {
        let sessions = self.sessions.lock().map_err(|_| "PTY 锁失败".to_owned())?;
        let handle = sessions
            .get(&id)
            .ok_or_else(|| format!("会话不存在: {id}"))?;
        handle
            .master
            .resize(PtySize {
                rows: rows.max(1),
                cols: columns.max(2),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| format!("调整 PTY 尺寸失败: {err}"))
    }

    /// 关闭会话。
    pub fn close(&self, id: u64) -> Result<(), String> {
        if let Some(mut handle) = self
            .sessions
            .lock()
            .map_err(|_| "PTY 锁失败".to_owned())?
            .remove(&id)
        {
            let _ = handle.child.kill();
        }
        Ok(())
    }

    /// 关闭全部会话（进程退出时）。
    pub fn close_all(&self) {
        if let Ok(mut sessions) = self.sessions.lock() {
            for (_, mut handle) in sessions.drain() {
                let _ = handle.child.kill();
            }
        }
    }
}
