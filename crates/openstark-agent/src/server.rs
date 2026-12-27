//! 协议循环：逐行读取 stdin 请求，按 method 分发，逐行写回 stdout。

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use serde_json::{Value, json};

use crate::git_ops;
use crate::lsp_server::LspManager;
use crate::protocol::{self, PROTOCOL_VERSION};
use crate::pty::PtyManager;

/// 协议事件输出通道（stdout 互斥写）。
type Emit = Arc<dyn Fn(String) + Send + Sync>;

/// agent 状态：根目录、终端、LSP、搜索取消标记与文件监听器。
struct ServerState {
    root: Mutex<Option<PathBuf>>,
    pty: PtyManager,
    lsp: LspManager,
    emit: Emit,
    /// 搜索任务：任务 id -> 取消标记。
    searches: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    /// 文件监听器（保持存活；重新监听时替换）。
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
}

impl ServerState {
    fn new(emit: Emit) -> Self {
        Self {
            root: Mutex::new(None),
            pty: PtyManager::new(),
            lsp: LspManager::new(),
            emit,
            searches: Mutex::new(HashMap::new()),
            watcher: Mutex::new(None),
        }
    }
}

/// 运行协议循环直到 stdin EOF。
pub fn run() -> anyhow::Result<()> {
    let stdout = Arc::new(Mutex::new(std::io::stdout()));
    let emit: Emit = {
        let stdout = stdout.clone();
        Arc::new(move |line: String| {
            if let Ok(mut out) = stdout.lock() {
                let _ = out.write_all(line.as_bytes());
                let _ = out.flush();
            }
        })
    };
    let state = Arc::new(ServerState::new(emit.clone()));
    let stdin = std::io::stdin();
    let mut reader = std::io::BufReader::new(stdin.lock());
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(trimmed) {
            Ok(value) => value,
            Err(err) => {
                let response = protocol::error_response(0, &format!("请求不是合法 JSON: {err}"));
                emit_response(&emit, &response);
                continue;
            }
        };
        let id = request.get("id").and_then(Value::as_u64).unwrap_or(0);
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        if method == "search" {
            // 搜索在后台线程执行，主循环继续处理 search_cancel 等请求
            let state_bg = state.clone();
            let emit_bg = emit.clone();
            let task_id = id;
            if let Ok(mut searches) = state.searches.lock() {
                searches.insert(task_id, Arc::new(AtomicBool::new(false)));
            }
            let spawned = std::thread::Builder::new()
                .name(format!("agent-search-{task_id}"))
                .spawn(move || {
                    let response = match dispatch_search(&state_bg, &params, task_id) {
                        Ok(result) => protocol::ok_response(task_id, result),
                        Err(err) => protocol::error_response(task_id, &err),
                    };
                    if let Ok(mut searches) = state_bg.searches.lock() {
                        searches.remove(&task_id);
                    }
                    emit_response(&emit_bg, &response);
                });
            if let Err(err) = spawned {
                emit_response(
                    &emit,
                    &protocol::error_response(id, &format!("启动搜索线程失败: {err}")),
                );
            }
            continue;
        }
        let response = match dispatch(&state, &method, &params, id) {
            Ok(result) => protocol::ok_response(id, result),
            Err(err) => protocol::error_response(id, &err),
        };
        emit_response(&emit, &response);
    }
    state.pty.close_all();
    state.lsp.stop_all();
    if let Ok(mut watcher) = state.watcher.lock() {
        watcher.take();
    }
    Ok(())
}

fn emit_response(emit: &Emit, response: &Value) {
    if let Ok(text) = serde_json::to_string(response) {
        emit(format!("{text}\n"));
    }
}

fn resolve_root(state: &ServerState, params: &Value) -> Result<PathBuf, String> {
    if let Some(root) = params.get("root").and_then(Value::as_str) {
        return Ok(PathBuf::from(root));
    }
    state
        .root
        .lock()
        .map_err(|_| "根目录锁失败".to_owned())?
        .clone()
        .ok_or_else(|| "尚未设置工作区根目录".to_owned())
}

fn dispatch(
    state: &Arc<ServerState>,
    method: &str,
    params: &Value,
    _id: u64,
) -> Result<Value, String> {
    match method {
        "ping" => Ok(json!({
            "version": PROTOCOL_VERSION,
            "hash": protocol::BUILD_HASH,
            "version_string": protocol::version_string(),
        })),
        "set_root" => {
            let root = params
                .get("root")
                .and_then(Value::as_str)
                .ok_or_else(|| "缺少 root 参数".to_owned())?;
            let path = PathBuf::from(root);
            if !path.is_dir() {
                return Err(format!("目录不存在: {root}"));
            }
            *state.root.lock().map_err(|_| "根目录锁失败".to_owned())? = Some(path);
            (state.emit)(json!({"event":"root_changed","root":root}).to_string() + "\n");
            Ok(json!({"root": root}))
        }
        "fs_read" => {
            let root = resolve_root(state, params)?;
            let relative = params
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "缺少 path 参数".to_owned())?;
            let text = std::fs::read_to_string(root.join(relative))
                .map_err(|err| format!("读取文件失败: {err}"))?;
            Ok(json!({"text": text}))
        }
        "fs_write" => {
            let root = resolve_root(state, params)?;
            let relative = params
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "缺少 path 参数".to_owned())?;
            let text = params
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let full = root.join(relative);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).map_err(|err| format!("创建目录失败: {err}"))?;
            }
            std::fs::write(&full, text).map_err(|err| format!("写入文件失败: {err}"))?;
            Ok(json!({"saved": relative}))
        }
        "fs_create" => {
            let root = resolve_root(state, params)?;
            let relative = params
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "缺少 path 参数".to_owned())?;
            let full = root.join(relative);
            if full.exists() {
                return Err(format!("文件已存在: {relative}"));
            }
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).map_err(|err| format!("创建目录失败: {err}"))?;
            }
            std::fs::write(&full, "").map_err(|err| format!("创建文件失败: {err}"))?;
            Ok(json!({"path": relative}))
        }
        "fs_create_dir" => {
            let root = resolve_root(state, params)?;
            let relative = params
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "缺少 path 参数".to_owned())?;
            std::fs::create_dir_all(root.join(relative))
                .map_err(|err| format!("创建目录失败: {err}"))?;
            Ok(json!({"path": relative}))
        }
        "fs_rename" => {
            let root = resolve_root(state, params)?;
            let from = params
                .get("from")
                .and_then(Value::as_str)
                .ok_or("缺少 from")?;
            let to = params.get("to").and_then(Value::as_str).ok_or("缺少 to")?;
            let target = root.join(to);
            if target.exists() {
                return Err(format!("目标已存在: {to}"));
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|err| format!("创建目录失败: {err}"))?;
            }
            std::fs::rename(root.join(from), target).map_err(|err| format!("重命名失败: {err}"))?;
            Ok(json!({"path": to}))
        }
        "fs_delete" => {
            let root = resolve_root(state, params)?;
            let relative = params
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "缺少 path 参数".to_owned())?;
            let full = root.join(relative);
            if full.is_dir() {
                std::fs::remove_dir_all(&full).map_err(|err| format!("删除目录失败: {err}"))?;
            } else if full.exists() {
                std::fs::remove_file(&full).map_err(|err| format!("删除文件失败: {err}"))?;
            }
            Ok(json!(null))
        }
        "fs_list" => {
            let root = resolve_root(state, params)?;
            let relative = params.get("path").and_then(Value::as_str).unwrap_or("");
            let dir = if relative.is_empty() {
                root.clone()
            } else {
                root.join(relative)
            };
            let mut entries = Vec::new();
            if let Ok(read_dir) = std::fs::read_dir(&dir) {
                for entry in read_dir.filter_map(Result::ok) {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if is_ignored_name(&name) {
                        continue;
                    }
                    let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                    let rel = if relative.is_empty() {
                        name.clone()
                    } else {
                        format!("{relative}/{name}")
                    };
                    entries.push(protocol::RemoteEntry {
                        name,
                        relative: rel,
                        is_dir,
                    });
                }
            }
            entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
            Ok(serde_json::to_value(entries).map_err(|e| e.to_string())?)
        }
        "fs_walk" => {
            let root = resolve_root(state, params)?;
            let mut files = Vec::new();
            collect_files(&root, &root, &mut files, 0);
            files.sort();
            Ok(json!({"files": files}))
        }
        "search" => Err("search 由后台线程处理".to_owned()),
        "search_cancel" => {
            let task = params.get("task").and_then(Value::as_u64).unwrap_or(0);
            if let Ok(searches) = state.searches.lock() {
                if task == 0 {
                    for cancel in searches.values() {
                        cancel.store(true, Ordering::Relaxed);
                    }
                } else if let Some(cancel) = searches.get(&task) {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Ok(json!(null))
        }
        "search_replace" => {
            let root = resolve_root(state, params)?;
            let pattern = params
                .get("pattern")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let replacement = params
                .get("replacement")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let options = search_options(params);
            let cancel = openstark_search::CancelFlag::new();
            let hits =
                openstark_search::replace_all(&root, &pattern, &replacement, &options, &cancel)
                    .map_err(|err| err.to_string())?;
            let total: usize = hits.iter().map(|hit| hit.count).sum();
            Ok(json!({
                "files": hits.len(),
                "total": total,
            }))
        }
        "fs_watch" => {
            let root = resolve_root(state, params)?;
            let emit = state.emit.clone();
            let mut watcher =
                notify::recommended_watcher(move |event: Result<notify::Event, notify::Error>| {
                    if let Ok(event) = event
                        && !event.paths.is_empty()
                    {
                        let paths: Vec<String> = event
                            .paths
                            .iter()
                            .map(|p| p.to_string_lossy().into_owned())
                            .collect();
                        let line = json!({"event": "fs_changed", "paths": paths});
                        if let Ok(text) = serde_json::to_string(&line) {
                            emit(format!("{text}\n"));
                        }
                    }
                })
                .map_err(|err| format!("创建文件监听失败: {err}"))?;
            notify::Watcher::watch(&mut watcher, &root, notify::RecursiveMode::Recursive)
                .map_err(|err| format!("监听目录失败: {err}"))?;
            if let Ok(mut slot) = state.watcher.lock() {
                *slot = Some(watcher);
            }
            Ok(json!({"root": root.to_string_lossy()}))
        }
        "fs_unwatch" => {
            if let Ok(mut slot) = state.watcher.lock() {
                *slot = None;
            }
            Ok(json!(null))
        }
        "pty_open" => {
            let root = params
                .get("root")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let columns = params.get("columns").and_then(Value::as_u64).unwrap_or(100) as u16;
            let rows = params.get("rows").and_then(Value::as_u64).unwrap_or(30) as u16;
            let preferred = params.get("session").and_then(Value::as_u64);
            let session = state.pty.open(
                preferred,
                root.as_deref(),
                columns,
                rows,
                state.emit.clone(),
            )?;
            Ok(json!({"session": session}))
        }
        "pty_write" => {
            let session = params.get("session").and_then(Value::as_u64).unwrap_or(0);
            let data = params
                .get("data")
                .and_then(Value::as_str)
                .map(|text| {
                    base64::engine::general_purpose::STANDARD
                        .decode(text)
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            state.pty.write(session, &data)?;
            Ok(json!(null))
        }
        "pty_resize" => {
            let session = params.get("session").and_then(Value::as_u64).unwrap_or(0);
            let columns = params.get("columns").and_then(Value::as_u64).unwrap_or(100) as u16;
            let rows = params.get("rows").and_then(Value::as_u64).unwrap_or(30) as u16;
            state.pty.resize(session, columns, rows)?;
            Ok(json!(null))
        }
        "pty_close" => {
            let session = params.get("session").and_then(Value::as_u64).unwrap_or(0);
            state.pty.close(session)?;
            Ok(json!(null))
        }
        "lsp_start" => {
            let language = params
                .get("language")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let cwd = params.get("root").and_then(Value::as_str);
            let override_path = params.get("override").and_then(Value::as_str);
            let preferred = params.get("server").and_then(Value::as_u64);
            let server =
                state
                    .lsp
                    .start(preferred, language, cwd, override_path, state.emit.clone())?;
            Ok(json!({"server": server}))
        }
        "lsp_send" => {
            let server = params.get("server").and_then(Value::as_u64).unwrap_or(0);
            let message = params.get("message").cloned().unwrap_or(Value::Null);
            state.lsp.send(server, &message)?;
            Ok(json!(null))
        }
        "lsp_stop" => {
            let server = params.get("server").and_then(Value::as_u64).unwrap_or(0);
            state.lsp.stop(server)?;
            Ok(json!(null))
        }
        "git_snapshot"
        | "git_branches"
        | "git_log"
        | "git_file_diff"
        | "git_cli"
        | "git_stash_list"
        | "git_stage"
        | "git_unstage"
        | "git_stage_all"
        | "git_stage_selection"
        | "git_commit"
        | "git_checkout"
        | "git_create_branch"
        | "git_merge"
        | "git_rollback_file"
        | "git_stash_save"
        | "git_stash_apply"
        | "git_stash_drop" => {
            let mut params = params.clone();
            if params.get("root").is_none() {
                let root = resolve_root(state, &params)?;
                params["root"] = Value::String(root.to_string_lossy().into_owned());
            }
            git_ops::handle(method, &params)
        }
        _ => Err(format!("未知方法: {method}")),
    }
}

fn search_options(params: &Value) -> openstark_search::SearchOptions {
    openstark_search::SearchOptions {
        case_sensitive: params
            .get("case_sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        regex: params
            .get("regex")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        whole_word: params
            .get("whole_word")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        include: string_array(params, "include"),
        exclude: string_array(params, "exclude"),
        directories: string_array(params, "directories"),
    }
}

/// 后台搜索任务：监听取消标记并提前退出。
fn dispatch_search(state: &ServerState, params: &Value, task_id: u64) -> Result<Value, String> {
    let root = resolve_root(state, params)?;
    let pattern = params
        .get("pattern")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let options = search_options(params);
    let cancel_flag = openstark_search::CancelFlag::new();
    let flag_bg = cancel_flag.clone();
    let cancel = state
        .searches
        .lock()
        .ok()
        .and_then(|searches| searches.get(&task_id).cloned());
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = stop.clone();
    if let Some(cancel) = cancel {
        let _ = std::thread::Builder::new()
            .name(format!("agent-search-cancel-{task_id}"))
            .spawn(move || {
                while !stop_bg.load(Ordering::Relaxed) {
                    if cancel.load(Ordering::Relaxed) {
                        flag_bg.cancel();
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            });
    }
    let result = openstark_search::search_cancellable(&root, &pattern, &options, &cancel_flag)
        .map_err(|err| err.to_string());
    stop.store(true, Ordering::Relaxed);
    let hits: Vec<protocol::RemoteHit> = result?
        .into_iter()
        .map(|hit| {
            let relative = hit
                .path
                .strip_prefix(&root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| hit.path.to_string_lossy().into_owned());
            protocol::RemoteHit {
                path: relative,
                line_number: hit.line_number,
                line: hit.line,
                ranges: hit
                    .ranges
                    .into_iter()
                    .map(|range| (range.start, range.end))
                    .collect(),
            }
        })
        .collect();
    serde_json::to_value(hits).map_err(|e| e.to_string())
}

fn string_array(params: &Value, key: &str) -> Vec<String> {
    params
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn is_ignored_name(name: &str) -> bool {
    matches!(
        name,
        "target" | ".git" | "node_modules" | "dist" | "build" | ".idea" | ".vscode" | "__pycache__"
    )
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<String>, depth: usize) {
    if depth > 24 {
        return;
    }
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_ignored_name(&name) {
            continue;
        }
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => collect_files(root, &path, out, depth + 1),
            Ok(kind) if kind.is_file() => {
                let relative = path
                    .strip_prefix(root)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| path.to_string_lossy().into_owned());
                out.push(relative);
            }
            _ => {}
        }
    }
}
