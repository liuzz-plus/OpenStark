//! LSP 接入：语言服务器生命周期、文档同步与编辑器 provider。
//!
//! 语言服务器从本机环境探测（PATH / 常见目录 / 设置覆盖），不内置运行时。
//! 请求通过 `openstark-lsp` 的 JSON-RPC 客户端异步发出，结果回到编辑器。

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{Result, anyhow};
use gpui::{App, Entity, SharedString, Task, Window};
use gpui_component::highlighter::Diagnostic;
use gpui_component::input::{
    CodeActionProvider, CompletionProvider, DefinitionProvider, EditorState, HoverProvider, Rope,
    RopeExt as _,
};
use lsp_types::{
    CodeAction, CodeActionOrCommand, CompletionContext, CompletionResponse, Hover, Location,
    LocationLink, Position, Range as LspRange, TextDocumentIdentifier, Uri, WorkspaceEdit,
};
use openstark_editor_core::LanguageKind;
use openstark_lsp::{
    LspClient, ResolvedServer, ServerKind, default_capabilities, path_to_uri, resolve_server,
};

use crate::settings::LspSettings;

struct RunningServer {
    client: LspClient,
    /// 初始化完成信号：provider 请求前等待此通道。
    ready: async_channel::Receiver<()>,
}

/// LSP 管理器：按语言维护客户端、文档版本与诊断集合。
#[derive(Default)]
pub struct LspManager {
    servers: HashMap<ServerKind, RunningServer>,
    documents: HashMap<String, i32>,
    diagnostics: HashMap<String, Vec<lsp_types::Diagnostic>>,
    failures: HashMap<ServerKind, String>,
    root_uri: Option<String>,
    workspace_root: Option<PathBuf>,
}

impl LspManager {
    /// 创建空管理器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置工作区根目录（用于 `rootUri`）。
    pub fn set_root(&mut self, root: Option<PathBuf>) {
        self.workspace_root = root.clone();
        self.root_uri = root.as_deref().map(path_to_uri);
    }

    /// 工作区根目录。
    pub fn root(&self) -> Option<&Path> {
        self.workspace_root.as_deref()
    }

    /// 是否已有某语言的服务器在运行。
    pub fn has_server(&self, kind: ServerKind) -> bool {
        self.servers.contains_key(&kind)
    }

    /// 启动失败信息。
    pub fn failure(&self, kind: ServerKind) -> Option<&str> {
        self.failures.get(&kind).map(String::as_str)
    }

    /// 为语言启动服务器（已启动则直接返回）。
    pub fn ensure_server(&mut self, kind: ServerKind, override_path: Option<&str>) -> bool {
        if self.servers.contains_key(&kind) {
            return true;
        }
        let Some(server) = resolve_server(kind, override_path) else {
            self.failures.insert(kind, "未在本机检测到服务器".into());
            return false;
        };
        let root = self.workspace_root.clone();
        match start_server(&server, root.as_deref(), self.root_uri.clone()) {
            Ok(running) => {
                self.failures.remove(&kind);
                self.servers.insert(kind, running);
                true
            }
            Err(err) => {
                self.failures.insert(kind, format!("{err:#}"));
                false
            }
        }
    }

    /// 通知文档打开并返回 URI。
    pub fn did_open(&mut self, kind: ServerKind, path: &Path, text: &str) -> Option<String> {
        let server = self.servers.get(&kind)?;
        let uri = path_to_uri(path);
        let version = self.documents.entry(uri.clone()).or_insert(0);
        *version += 1;
        let _ = server
            .client
            .did_open(&uri, kind.language_id(), *version, text);
        Some(uri)
    }

    /// 通知文档内容变化。
    pub fn did_change(&mut self, kind: ServerKind, path: &Path, text: &str) {
        if let Some(server) = self.servers.get(&kind) {
            let uri = path_to_uri(path);
            let version = self.documents.entry(uri.clone()).or_insert(0);
            *version += 1;
            let _ = server.client.did_change(&uri, *version, text);
        }
    }

    /// 通知文档关闭。
    pub fn did_close(&mut self, kind: ServerKind, path: &Path) {
        if let Some(server) = self.servers.get(&kind) {
            let uri = path_to_uri(path);
            self.documents.remove(&uri);
            let _ = server.client.did_close(&uri);
        }
    }

    /// 轮询服务器通知，返回是否有诊断更新。
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        let mut replies: Vec<(ServerKind, serde_json::Value, serde_json::Value)> = Vec::new();
        for (kind, server) in &self.servers {
            for (method, message) in server.client.drain_notifications() {
                match method.as_str() {
                    "textDocument/publishDiagnostics" => {
                        let uri = message
                            .pointer("/params/uri")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_owned();
                        let diagnostics: Vec<lsp_types::Diagnostic> = message
                            .pointer("/params/diagnostics")
                            .cloned()
                            .and_then(|v| serde_json::from_value(v).ok())
                            .unwrap_or_default();
                        self.diagnostics.insert(uri, diagnostics);
                        changed = true;
                    }
                    "workspace/configuration" => {
                        if let Some(id) = message.get("id").cloned() {
                            let count = message
                                .pointer("/params/items")
                                .and_then(|v| v.as_array())
                                .map(|items| items.len())
                                .unwrap_or(0);
                            let results =
                                serde_json::Value::Array(vec![serde_json::json!({}); count]);
                            replies.push((*kind, id, results));
                        }
                    }
                    "window/workDoneProgress/create"
                    | "client/registerCapability"
                    | "client/unregisterCapability" => {
                        if let Some(id) = message.get("id").cloned() {
                            replies.push((*kind, id, serde_json::Value::Null));
                        }
                    }
                    _ => {}
                }
            }
        }
        for (kind, id, result) in replies {
            if let Some(server) = self.servers.get(&kind) {
                let _ = server.client.respond(&id, result);
            }
        }
        changed
    }

    /// 指定 URI 的诊断列表。
    pub fn diagnostics(&self, uri: &str) -> &[lsp_types::Diagnostic] {
        self.diagnostics
            .get(uri)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// 全部诊断（URI -> 诊断列表），用于「问题」面板汇总。
    pub fn all_diagnostics(&self) -> Vec<(&str, &[lsp_types::Diagnostic])> {
        self.diagnostics
            .iter()
            .map(|(uri, diagnostics)| (uri.as_str(), diagnostics.as_slice()))
            .collect()
    }

    /// 运行中的服务器列表。
    pub fn statuses(&self) -> Vec<(ServerKind, bool)> {
        ServerKind::ALL
            .iter()
            .map(|kind| (*kind, self.servers.contains_key(kind)))
            .collect()
    }

    /// 指定 URI 的诊断严重度计数（错误, 警告）。
    pub fn diagnostic_counts(&self, uri: &str) -> (usize, usize) {
        let mut errors = 0;
        let mut warnings = 0;
        for diagnostic in self.diagnostics(uri) {
            match diagnostic.severity {
                Some(lsp_types::DiagnosticSeverity::ERROR) => errors += 1,
                Some(lsp_types::DiagnosticSeverity::WARNING) => warnings += 1,
                _ => {}
            }
        }
        (errors, warnings)
    }

    /// 停止指定语言的服务器（状态栏原状态图标点击停止）。
    pub fn stop_server(&mut self, kind: ServerKind) {
        if let Some(server) = self.servers.remove(&kind) {
            server.client.shutdown();
        }
    }

    /// 关闭所有服务器。
    pub fn shutdown_all(&mut self) {
        for (_, server) in self.servers.drain() {
            server.client.shutdown();
        }
    }
}

/// LSP 传输抽象：本地 `LspClient` 与远端转发客户端共用编辑器 provider。
pub trait LspTransport: Clone + 'static {
    /// 发送请求并返回等待响应的通道。
    fn request(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<async_channel::Receiver<serde_json::Value>>;
    /// 发送通知。
    fn notify(&self, method: &str, params: serde_json::Value) -> Result<()>;
}

impl LspTransport for LspClient {
    fn request(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<async_channel::Receiver<serde_json::Value>> {
        LspClient::request(self, method, params)
    }

    fn notify(&self, method: &str, params: serde_json::Value) -> Result<()> {
        LspClient::notify(self, method, params)
    }
}

fn start_server(
    server: &ResolvedServer,
    cwd: Option<&Path>,
    root_uri: Option<String>,
) -> Result<RunningServer> {
    let client = LspClient::spawn(server, cwd)?;
    let init_rx = client.initialize(root_uri, default_capabilities())?;
    let (ready_tx, ready_rx) = async_channel::unbounded::<()>();
    let client_clone = client.clone();
    std::thread::Builder::new()
        .name("openstark-lsp-init".into())
        .spawn(move || {
            let _ = init_rx.recv_blocking();
            let _ = client_clone.initialized();
            let _ = ready_tx.send_blocking(());
        })?;
    Ok(RunningServer {
        client,
        ready: ready_rx,
    })
}

/// 把编辑器语言映射为语言服务器种类。
pub fn language_to_server(language: LanguageKind) -> Option<ServerKind> {
    match language {
        LanguageKind::Java => Some(ServerKind::Jdtls),
        LanguageKind::TypeScript | LanguageKind::JavaScript => Some(ServerKind::TypeScript),
        LanguageKind::Html => Some(ServerKind::Html),
        LanguageKind::Css => Some(ServerKind::Css),
        LanguageKind::Json => Some(ServerKind::Json),
        _ => None,
    }
}

/// 打开文件时按语言启动服务器并同步文档。
pub fn sync_document_open(
    manager: &mut LspManager,
    language: LanguageKind,
    path: &Path,
    text: &str,
    overrides: &LspSettings,
) -> Option<(ServerKind, String)> {
    let kind = language_to_server(language)?;
    if !manager.ensure_server(kind, overrides.get(kind)) {
        return None;
    }
    let uri = manager.did_open(kind, path, text)?;
    Some((kind, uri))
}

/// LSP 位置（UTF-16 列）→ Rope 字节偏移。
pub fn lsp_position_to_offset(text: &Rope, position: Position) -> usize {
    let line = position.line as usize;
    if line >= text.lines_len() {
        return text.len();
    }
    let line_start = text.line_start_offset(line);
    let line_end = text.line_end_offset(line);
    let utf16_start = text.offset_to_offset_utf16(line_start);
    let utf16_target = utf16_start + position.character as usize;
    text.offset_utf16_to_offset(utf16_target)
        .clamp(line_start, line_end)
}

/// Rope 字节偏移 → LSP 位置（UTF-16 列）。
pub fn offset_to_lsp_position(text: &Rope, offset: usize) -> Position {
    let offset = offset.min(text.len());
    let row = text.offset_to_point(offset).row;
    let line_start = text.line_start_offset(row);
    let utf16 = text.offset_to_offset_utf16(offset);
    let utf16_start = text.offset_to_offset_utf16(line_start);
    Position::new(row as u32, (utf16.saturating_sub(utf16_start)) as u32)
}

/// LSP 范围 → 字节范围。
pub fn lsp_range_to_offsets(text: &Rope, range: LspRange) -> Range<usize> {
    let start = lsp_position_to_offset(text, range.start);
    let end = lsp_position_to_offset(text, range.end).max(start);
    start..end
}

/// 为编辑器安装 LSP provider（补全 / 悬停 / 跳转定义 / 代码操作）。
pub fn install_providers(
    state: &Entity<EditorState>,
    client: LspClient,
    ready: async_channel::Receiver<()>,
    path: PathBuf,
    cx: &mut App,
) {
    install_providers_with(state, client, ready, path_to_uri(&path), cx);
}

/// 为编辑器安装 LSP provider（传输由调用方指定：本地或远端转发，URI 为完整文档 URI）。
pub fn install_providers_with<T: LspTransport>(
    state: &Entity<EditorState>,
    client: T,
    ready: async_channel::Receiver<()>,
    uri: String,
    cx: &mut App,
) {
    let provider = Rc::new(RemoteLspProvider { client, ready, uri });
    let completion: Rc<dyn CompletionProvider> = provider.clone();
    let hover: Rc<dyn HoverProvider> = provider.clone();
    let definition: Rc<dyn DefinitionProvider> = provider.clone();
    let code_actions: Rc<dyn CodeActionProvider> = provider;
    state.update(cx, |state, cx| {
        let lsp = state.lsp_mut();
        lsp.completion_provider = Some(completion);
        lsp.hover_provider = Some(hover);
        lsp.definition_provider = Some(definition);
        lsp.code_action_providers = vec![code_actions];
        state.refresh(cx);
    });
}

/// 取得服务器客户端的就绪通道副本。
pub fn server_handle(
    manager: &LspManager,
    kind: ServerKind,
) -> Option<(LspClient, async_channel::Receiver<()>)> {
    manager
        .servers
        .get(&kind)
        .map(|server| (server.client.clone(), server.ready.clone()))
}

struct RemoteLspProvider<T: LspTransport> {
    client: T,
    ready: async_channel::Receiver<()>,
    uri: String,
}

impl<T: LspTransport> RemoteLspProvider<T> {
    fn text_document(&self) -> TextDocumentIdentifier {
        let uri: Uri = self
            .uri
            .parse()
            .unwrap_or_else(|_| "file:///".parse().expect("静态 URI 合法"));
        TextDocumentIdentifier { uri }
    }

    /// 发送异步请求：先等待 initialize 完成，再等待响应。
    fn request(
        &self,
        method: &str,
        params: serde_json::Value,
        cx: &mut App,
    ) -> Task<Result<serde_json::Value>> {
        let client = self.client.clone();
        let ready = self.ready.clone();
        let method = method.to_owned();
        cx.spawn(async move |_cx| {
            let _ = ready.recv().await;
            let rx = client.request(&method, params)?;
            let value = rx.recv().await.map_err(|_| anyhow!("LSP 连接已关闭"))?;
            if let Some(error) = value.get("error")
                && !error.is_null()
            {
                anyhow::bail!("LSP 错误: {error}");
            }
            Ok(value
                .get("result")
                .cloned()
                .unwrap_or(serde_json::Value::Null))
        })
    }

    fn params(&self, extra: serde_json::Value) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        map.insert(
            "textDocument".into(),
            serde_json::to_value(self.text_document()).unwrap_or_default(),
        );
        if let Some(obj) = extra.as_object() {
            for (k, v) in obj {
                map.insert(k.clone(), v.clone());
            }
        }
        serde_json::Value::Object(map)
    }
}

impl<T: LspTransport> CompletionProvider for RemoteLspProvider<T> {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        trigger: CompletionContext,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let position = offset_to_lsp_position(text, offset);
        let context = serde_json::to_value(trigger).ok();
        let mut extra = serde_json::Map::new();
        extra.insert(
            "position".into(),
            serde_json::to_value(position).unwrap_or_default(),
        );
        if let Some(context) = context {
            extra.insert("context".into(), context);
        }
        let params = self.params(serde_json::Value::Object(extra));
        let request = self.request("textDocument/completion", params, cx);
        cx.spawn(async move |_cx| {
            let value = request.await?;
            if value.is_null() {
                return Ok(CompletionResponse::Array(Vec::new()));
            }
            let response: CompletionResponse = serde_json::from_value(value)
                .unwrap_or_else(|_| CompletionResponse::Array(Vec::new()));
            Ok(response)
        })
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        new_text
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '.')
    }
}

impl<T: LspTransport> HoverProvider for RemoteLspProvider<T> {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Option<Hover>>> {
        let position = offset_to_lsp_position(text, offset);
        let params = self.params(serde_json::json!({ "position": position }));
        let request = self.request("textDocument/hover", params, cx);
        cx.spawn(async move |_cx| {
            let value = request.await?;
            let hover: Option<Hover> = serde_json::from_value(value).unwrap_or(None);
            Ok(hover)
        })
    }
}

impl<T: LspTransport> DefinitionProvider for RemoteLspProvider<T> {
    fn definitions(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<LocationLink>>> {
        let position = offset_to_lsp_position(text, offset);
        let params = self.params(serde_json::json!({ "position": position }));
        let request = self.request("textDocument/definition", params, cx);
        cx.spawn(async move |_cx| {
            let value = request.await?;
            Ok(locations_from_value(value))
        })
    }
}

fn locations_from_value(value: serde_json::Value) -> Vec<LocationLink> {
    if value.is_null() {
        return Vec::new();
    }
    if let Ok(links) = serde_json::from_value::<Vec<LocationLink>>(value.clone()) {
        return links;
    }
    if let Ok(location) = serde_json::from_value::<Location>(value.clone()) {
        return vec![LocationLink {
            origin_selection_range: None,
            target_uri: location.uri,
            target_range: location.range,
            target_selection_range: location.range,
        }];
    }
    if let Ok(locations) = serde_json::from_value::<Vec<Location>>(value) {
        return locations
            .into_iter()
            .map(|location| LocationLink {
                origin_selection_range: None,
                target_uri: location.uri,
                target_range: location.range,
                target_selection_range: location.range,
            })
            .collect();
    }
    Vec::new()
}

impl<T: LspTransport> CodeActionProvider for RemoteLspProvider<T> {
    fn id(&self) -> SharedString {
        "openstark-lsp".into()
    }

    fn code_actions(
        &self,
        state: Entity<EditorState>,
        range: Range<usize>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<CodeAction>>> {
        let text = state.read(cx).text().clone();
        let start = offset_to_lsp_position(&text, range.start);
        let end = offset_to_lsp_position(&text, range.end);
        let params = self.params(serde_json::json!({
            "range": LspRange { start, end },
            "context": { "diagnostics": [] },
        }));
        let request = self.request("textDocument/codeAction", params, cx);
        let uri = self.uri.clone();
        let _ = uri;
        cx.spawn(async move |_cx| {
            let value = request.await?;
            let actions: Vec<CodeActionOrCommand> =
                serde_json::from_value(value).unwrap_or_default();
            Ok(actions
                .into_iter()
                .filter_map(|item| match item {
                    CodeActionOrCommand::CodeAction(action) => Some(action),
                    CodeActionOrCommand::Command(_) => None,
                })
                .collect())
        })
    }

    fn perform_code_action(
        &self,
        state: Entity<EditorState>,
        action: CodeAction,
        _push_to_history: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<()>> {
        if let Some(edit) = action.edit {
            apply_workspace_edit(&state, &self.uri, &edit, window, cx);
        }
        if let Some(command) = action.command
            && let Some(arguments) = command.arguments
        {
            for argument in arguments {
                if let Ok(edit) = serde_json::from_value::<WorkspaceEdit>(argument) {
                    apply_workspace_edit(&state, &self.uri, &edit, window, cx);
                }
            }
        }
        Task::ready(Ok(()))
    }
}

/// LSP 端点：本地客户端或远端转发客户端。
#[derive(Clone)]
pub enum LspEndpoint {
    /// 本地语言服务器。
    Local(LspClient),
    /// 远端 agent 转发的语言服务器。
    Remote(RemoteLspClient),
}

impl LspTransport for LspEndpoint {
    fn request(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<async_channel::Receiver<serde_json::Value>> {
        match self {
            LspEndpoint::Local(client) => client.request(method, params),
            LspEndpoint::Remote(client) => client.request(method, params),
        }
    }

    fn notify(&self, method: &str, params: serde_json::Value) -> Result<()> {
        match self {
            LspEndpoint::Local(client) => client.notify(method, params),
            LspEndpoint::Remote(client) => client.notify(method, params),
        }
    }
}

/// 远端语言服务器转发客户端：把 LSP 请求经远端 agent 转发，并从远端事件流接收响应与通知。
#[derive(Clone)]
pub struct RemoteLspClient {
    inner: std::sync::Arc<RemoteLspInner>,
}

struct RemoteLspInner {
    handle: openstark_remote::RemoteHandle,
    server: std::sync::atomic::AtomicU64,
    next_id: std::sync::atomic::AtomicU64,
    pending:
        std::sync::Mutex<std::collections::HashMap<u64, async_channel::Sender<serde_json::Value>>>,
    notifications: std::sync::Mutex<Vec<(String, serde_json::Value)>>,
    ready: std::sync::atomic::AtomicBool,
    root: String,
    language: String,
}

impl RemoteLspClient {
    /// 创建远端 LSP 客户端（语言服务器在 `start` 时经 `lsp_start` 拉起）。
    pub fn new(handle: openstark_remote::RemoteHandle, root: String, language: String) -> Self {
        Self {
            inner: std::sync::Arc::new(RemoteLspInner {
                handle,
                server: std::sync::atomic::AtomicU64::new(0),
                next_id: std::sync::atomic::AtomicU64::new(1),
                pending: std::sync::Mutex::new(std::collections::HashMap::new()),
                notifications: std::sync::Mutex::new(Vec::new()),
                ready: std::sync::atomic::AtomicBool::new(false),
                root,
                language,
            }),
        }
    }

    /// 是否已完成 `initialize` / `initialized` 握手。
    pub fn is_ready(&self) -> bool {
        self.inner.ready.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// 已接入的远端 server id（0 表示未启动）。
    pub fn server_id(&self) -> u64 {
        self.inner.server.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn route_message(&self, message: serde_json::Value) {
        if let Some(id) = message.get("id").and_then(serde_json::Value::as_u64) {
            let is_response = message.get("method").is_none()
                && (message.get("result").is_some() || message.get("error").is_some());
            if is_response
                && let Ok(mut pending) = self.inner.pending.lock()
                && let Some(tx) = pending.remove(&id)
            {
                let _ = tx.send_blocking(message);
                return;
            }
        }
        if let Some(method) = message.get("method").and_then(|v| v.as_str()) {
            let method = method.to_owned();
            let is_request = message.get("id").is_some();
            if is_request {
                let id = message
                    .get("id")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null);
                let needs_reply = matches!(
                    method.as_str(),
                    "workspace/configuration"
                        | "window/workDoneProgress/create"
                        | "client/registerCapability"
                        | "client/unregisterCapability"
                );
                if needs_reply {
                    let result = if method == "workspace/configuration" {
                        let count = message
                            .pointer("/params/items")
                            .and_then(|v| v.as_array())
                            .map(|items| items.len())
                            .unwrap_or(0);
                        serde_json::Value::Array(vec![serde_json::json!({}); count])
                    } else {
                        serde_json::Value::Null
                    };
                    let _ = self.respond(&id, result);
                }
            } else if let Ok(mut notifications) = self.inner.notifications.lock() {
                notifications.push((method, message));
            }
        }
    }

    /// 启动远端语言服务器并完成 `initialize` / `initialized` 握手（阻塞，应在后台线程调用）。
    pub fn start(&self, root_uri: Option<String>) -> Result<()> {
        let server = self.inner.handle.allocate_session_id();
        let rx = self.inner.handle.register_lsp(server);
        let pump = self.clone();
        let _ = std::thread::Builder::new()
            .name(format!("openstark-remote-lsp-{server}"))
            .spawn(move || {
                while let Ok(message) = rx.recv_blocking() {
                    pump.route_message(message);
                }
            });
        let started =
            self.inner
                .handle
                .lsp_start(&self.inner.root, &self.inner.language, Some(server))?;
        self.inner
            .server
            .store(started, std::sync::atomic::Ordering::Relaxed);
        // 远端语言服务器无法看到本机进程，processId 传 null，避免服务器检测父进程不存在后自行退出
        let params = serde_json::json!({
            "processId": serde_json::Value::Null,
            "rootUri": root_uri,
            "capabilities": default_capabilities(),
            "workspaceFolders": root_uri.map(|uri| vec![serde_json::json!({"uri": uri, "name": "workspace"})]),
        });
        let rx = self.request("initialize", params)?;
        let response = rx
            .recv_blocking()
            .map_err(|_| anyhow!("远端 LSP 初始化响应通道关闭"))?;
        if let Some(error) = response.get("error")
            && !error.is_null()
        {
            self.stop();
            anyhow::bail!("远端 LSP 初始化失败: {error}");
        }
        self.notify("initialized", serde_json::json!({}))?;
        self.inner
            .ready
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    fn send_message(&self, message: &serde_json::Value) -> Result<()> {
        let server = self.inner.server.load(std::sync::atomic::Ordering::Relaxed);
        if server == 0 {
            anyhow::bail!("远端语言服务器尚未启动");
        }
        self.inner.handle.lsp_send(server, message)
    }

    /// 取走服务器发出的通知（非阻塞）。
    pub fn drain_notifications(&self) -> Vec<(String, serde_json::Value)> {
        self.inner
            .notifications
            .lock()
            .map(|mut items| std::mem::take(&mut *items))
            .unwrap_or_default()
    }

    /// 打开文档。
    pub fn did_open(&self, uri: &str, language_id: &str, version: i32, text: &str) -> Result<()> {
        self.notify(
            "textDocument/didOpen",
            serde_json::json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": language_id,
                    "version": version,
                    "text": text,
                }
            }),
        )
    }

    /// 文档全量变更。
    pub fn did_change(&self, uri: &str, version: i32, text: &str) -> Result<()> {
        self.notify(
            "textDocument/didChange",
            serde_json::json!({
                "textDocument": {"uri": uri, "version": version},
                "contentChanges": [{"text": text}],
            }),
        )
    }

    /// 关闭文档。
    pub fn did_close(&self, uri: &str) -> Result<()> {
        self.notify(
            "textDocument/didClose",
            serde_json::json!({"textDocument": {"uri": uri}}),
        )
    }

    /// 响应服务器发起的请求。
    pub fn respond(&self, id: &serde_json::Value, result: serde_json::Value) -> Result<()> {
        let message = serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result});
        self.send_message(&message)
    }

    /// 停止远端语言服务器。
    pub fn stop(&self) {
        let server = self
            .inner
            .server
            .swap(0, std::sync::atomic::Ordering::Relaxed);
        if server != 0 {
            let _ = self.inner.handle.lsp_stop(server);
            self.inner.handle.unregister_lsp(server);
        }
    }
}

impl LspTransport for RemoteLspClient {
    fn request(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<async_channel::Receiver<serde_json::Value>> {
        let id = self
            .inner
            .next_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = async_channel::bounded(1);
        self.inner
            .pending
            .lock()
            .map_err(|_| anyhow!("远端 LSP 状态锁失败"))?
            .insert(id, tx);
        let message = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        if let Err(err) = self.send_message(&message) {
            if let Ok(mut pending) = self.inner.pending.lock() {
                pending.remove(&id);
            }
            return Err(err);
        }
        Ok(rx)
    }

    fn notify(&self, method: &str, params: serde_json::Value) -> Result<()> {
        let message = serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        self.send_message(&message)
    }
}

/// 把 WorkspaceEdit 中针对当前文档的 changes 应用到编辑器。
pub fn apply_workspace_edit(
    state: &Entity<EditorState>,
    current_uri: &str,
    edit: &WorkspaceEdit,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(changes) = &edit.changes else {
        return;
    };
    let Some((_, edits)) = changes.iter().find(|(uri, _)| uri.as_str() == current_uri) else {
        return;
    };
    let edits = edits.clone();
    state.update(cx, |state, cx| {
        state.apply_lsp_edits(&edits, window, cx);
    });
}

/// 把 LSP 诊断转为 gpui-component 诊断。
pub fn diagnostics_for_state(
    state: &Entity<EditorState>,
    diagnostics: &[lsp_types::Diagnostic],
    cx: &mut App,
) {
    let converted: Vec<Diagnostic> = diagnostics.iter().cloned().map(Into::into).collect();
    state.update(cx, |state, cx| {
        if let Some(set) = state.diagnostics_mut() {
            set.clear();
            for diagnostic in converted.clone() {
                set.push(diagnostic);
            }
        }
        cx.notify();
    });
}

/// 把 `file://` URI 还原为本地路径（Windows 路径去掉前导斜杠）。
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let decoded = percent_decode(rest);
    let path = if cfg!(target_os = "windows") {
        let trimmed = decoded.strip_prefix('/').unwrap_or(&decoded);
        trimmed.to_owned()
    } else {
        decoded
    };
    Some(PathBuf::from(path))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(high), Some(low)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push((high * 16 + low) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 解析 `textDocument/references` 或 `definition` 响应中的 Location 列表。
pub fn parse_locations(value: &serde_json::Value) -> Vec<Location> {
    if value.is_null() {
        return Vec::new();
    }
    if let Ok(locations) = serde_json::from_value::<Vec<Location>>(value.clone()) {
        return locations;
    }
    if let Ok(location) = serde_json::from_value::<Location>(value.clone()) {
        return vec![location];
    }
    Vec::new()
}

/// 解析 `textDocument/formatting` / `rename` 响应中的 TextEdit 列表。
pub fn parse_text_edits(value: &serde_json::Value) -> Vec<lsp_types::TextEdit> {
    if value.is_null() {
        return Vec::new();
    }
    if let Ok(edits) = serde_json::from_value::<Vec<lsp_types::TextEdit>>(value.clone()) {
        return edits;
    }
    Vec::new()
}

/// 把 TextEdit 列表应用到文本文本（从后往前替换，按 UTF-16 转换后的字节范围）。
pub fn apply_edits_to_text(text: &str, edits: &[lsp_types::TextEdit]) -> String {
    let rope = Rope::from(text);
    let mut ranges: Vec<(std::ops::Range<usize>, String)> = edits
        .iter()
        .map(|edit| {
            let range = lsp_range_to_offsets(&rope, edit.range);
            (range, edit.new_text.clone())
        })
        .collect();
    ranges.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut out = text.to_owned();
    for (range, new_text) in ranges {
        let start = range.start.min(out.len());
        let end = range.end.min(out.len()).max(start);
        if out.is_char_boundary(start) && out.is_char_boundary(end) {
            out.replace_range(start..end, &new_text);
        }
    }
    out
}

/// 取得某语言的 LSP `(Client, 就绪通道, URI)`，用于发引用/格式化/重命名请求。
pub fn session_for_language(
    manager: &LspManager,
    language: LanguageKind,
    path: &Path,
) -> Option<(LspClient, async_channel::Receiver<()>, String)> {
    let kind = language_to_server(language)?;
    let (client, ready) = server_handle(manager, kind)?;
    Some((client, ready, path_to_uri(path)))
}

/// 在后台任务中向 LSP 发请求并等待结果。
pub fn request_async<T: LspTransport>(
    client: T,
    ready: async_channel::Receiver<()>,
    method: &str,
    params: serde_json::Value,
) -> impl std::future::Future<Output = Result<serde_json::Value>> + 'static {
    let method = method.to_owned();
    async move {
        let _ = ready.recv().await;
        let rx = client.request(&method, params)?;
        let value = rx.recv().await.map_err(|_| anyhow!("LSP 连接已关闭"))?;
        if let Some(error) = value.get("error")
            && !error.is_null()
        {
            anyhow::bail!("LSP 错误: {error}");
        }
        Ok(value
            .get("result")
            .cloned()
            .unwrap_or(serde_json::Value::Null))
    }
}

#[cfg(test)]
mod tests {
    use super::{lsp_position_to_offset, offset_to_lsp_position};
    use gpui_component::input::{Rope, RopeExt as _};
    use lsp_types::Position;

    #[test]
    fn lsp_positions_round_trip_with_utf16_columns() {
        let text = Rope::from("ab\n中文🎉x\n");
        assert_eq!(lsp_position_to_offset(&text, Position::new(1, 0)), 3);
        assert_eq!(offset_to_lsp_position(&text, 3), Position::new(1, 0));
        // 偏移按字节：第一行 3 字节，中文各 3 字节，emoji 4 字节；UTF-16 列中文各 1、emoji 占 2
        let before_emoji = lsp_position_to_offset(&text, Position::new(1, 2));
        assert_eq!(before_emoji, 9);
        assert_eq!(
            offset_to_lsp_position(&text, before_emoji),
            Position::new(1, 2)
        );
        let after_emoji = lsp_position_to_offset(&text, Position::new(1, 4));
        assert_eq!(after_emoji, 13);
        assert_eq!(
            offset_to_lsp_position(&text, after_emoji),
            Position::new(1, 4)
        );
        let _ = text.lines_len();
    }

    #[test]
    fn uri_to_path_round_trips_windows_path() {
        let uri = openstark_lsp::path_to_uri(std::path::Path::new("C:/Work/项目/a.java"));
        let path = super::uri_to_path(&uri).expect("可还原路径");
        assert!(path.to_string_lossy().contains("项目"));
        assert!(path.to_string_lossy().ends_with("a.java"));
    }

    #[test]
    fn parse_locations_accepts_single_and_array() {
        let one = serde_json::json!({
            "uri": "file:///a.java",
            "range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}}
        });
        assert_eq!(super::parse_locations(&one).len(), 1);
        let many = serde_json::json!([one, one]);
        assert_eq!(super::parse_locations(&many).len(), 2);
        assert!(super::parse_locations(&serde_json::Value::Null).is_empty());
    }

    #[test]
    fn apply_edits_to_text_applies_in_reverse_order() {
        let edits = vec![
            lsp_types::TextEdit {
                range: lsp_types::Range::new(
                    lsp_types::Position::new(0, 0),
                    lsp_types::Position::new(0, 3),
                ),
                new_text: "Out".into(),
            },
            lsp_types::TextEdit {
                range: lsp_types::Range::new(
                    lsp_types::Position::new(1, 0),
                    lsp_types::Position::new(1, 1),
                ),
                new_text: "IN".into(),
            },
        ];
        assert_eq!(
            super::apply_edits_to_text(
                "old
a", &edits
            ),
            "Out
IN"
        );
    }
}
