use super::*;

/// 远端文件标识：所属连接与相对路径。
#[derive(Debug, Clone)]
pub struct RemoteTarget {
    /// 所属连接（用于匹配当前会话与状态栏）。
    pub connection: openstark_remote::RemoteConnection,
    /// 相对工作区根的路径（正斜杠）。
    pub relative: String,
}

impl AppShell {
    /// 请求连接远程工作区：规则同 `request_open_folder`（远程工作区只支持在此窗口打开）。
    pub(super) fn request_connect_remote(
        &mut self,
        connection: RemoteConnection,
        cx: &mut Context<Self>,
    ) {
        if !self.has_open_workspace() {
            self.connect_remote(connection, cx);
            return;
        }
        self.workspace_switch = Some(WorkspaceTarget::Remote(connection));
        cx.notify();
    }

    pub(super) fn open_connect_form(
        &mut self,
        connection: Option<RemoteConnection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = connection
            .map(|c| ConnectForm::from_connection(&c))
            .unwrap_or_default();
        self.set_connect_form(form, window, cx);
        self.remote.error = None;
        cx.notify();
    }

    pub(super) fn set_connect_form(
        &mut self,
        form: ConnectForm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host_placeholder: SharedString = match form.kind {
            openstark_remote::RemoteKind::Ssh => "user@host".into(),
            openstark_remote::RemoteKind::Wsl => "Ubuntu-22.04".into(),
        };
        self.remote_name_input.update(cx, |state, cx| {
            state.set_value(form.name.clone(), window, cx);
        });
        self.remote_group_input.update(cx, |state, cx| {
            state.set_value(form.group.clone(), window, cx);
        });
        self.remote_host_input.update(cx, |state, cx| {
            state.set_placeholder(host_placeholder.clone(), window, cx);
            state.set_value(form.host.clone(), window, cx);
        });
        self.remote_port_input.update(cx, |state, cx| {
            state.set_value(form.port.clone(), window, cx);
        });
        self.remote_identity_input.update(cx, |state, cx| {
            state.set_value(form.identity.clone(), window, cx);
        });
        self.remote_path_input.update(cx, |state, cx| {
            state.set_value(form.path.clone(), window, cx);
        });
        self.remote.form = Some(form);
        cx.notify();
    }

    pub(super) fn read_connect_form(&self, cx: &Context<Self>) -> ConnectForm {
        let mut form = self.remote.form.clone().unwrap_or_default();
        form.name = self.remote_name_input.read(cx).value().to_string();
        form.group = self.remote_group_input.read(cx).value().to_string();
        form.host = self.remote_host_input.read(cx).value().to_string();
        form.port = self.remote_port_input.read(cx).value().to_string();
        form.identity = self.remote_identity_input.read(cx).value().to_string();
        form.path = self.remote_path_input.read(cx).value().to_string();
        form
    }

    pub(super) fn submit_connect_form(&mut self, cx: &mut Context<Self>) {
        let form = self.read_connect_form(cx);
        match form.to_connection() {
            Ok(connection) => {
                self.remote.form = None;
                self.remote.error = None;
                self.remote.config.upsert(connection.clone());
                self.remote.save(self.data_dir.as_deref());
                self.request_connect_remote(connection, cx);
            }
            Err(err) => {
                self.remote.error = Some(err);
                cx.notify();
            }
        }
    }

    pub(super) fn connect_remote(&mut self, connection: RemoteConnection, cx: &mut Context<Self>) {
        if self.remote.session.is_some() {
            self.shutdown_remote_lsp();
            self.remote.clear_session();
        }
        self.remote.connecting = Some(connection.name.clone());
        self.remote.error = None;
        let connection_bg = connection.clone();
        let task = cx
            .background_executor()
            .spawn(async move { crate::remote::connect_and_load(&connection_bg) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                shell.remote.connecting = None;
                match result {
                    Ok((session, entries, files, git)) => {
                        shell.remote.session = Some(session.clone());
                        shell.remote.listings.insert(String::new(), entries);
                        shell.remote.expanded.clear();
                        shell.remote.files = files;
                        if let Some(git) = git {
                            shell.remote.apply_git(&git);
                        } else {
                            shell.remote.changes.clear();
                            shell.remote.branch.clear();
                            shell.remote.branches.clear();
                            shell.remote.log.clear();
                            shell.remote.stashes.clear();
                            shell.remote.git_loaded = false;
                        }
                        shell.git.root = Some(PathBuf::from(&session.connection.path));
                        shell.git.loaded = false;
                        shell.git.selected_file = None;
                        shell.git.diff = None;
                        shell.sync_git_diff_model(None);
                        shell.git.checked.clear();
                        shell.panel = Panel::Files;
                        shell.side_open = true;
                        shell.show_background_notification(format!(
                            "已连接 {}",
                            session.connection.label_with_project()
                        ));
                        shell.start_remote_events(cx);
                        shell.refresh_git(cx);
                    }
                    Err(err) => {
                        shell.remote.error = Some(format!("连接失败：{err:#}"));
                        shell.show_toast(format!("连接失败：{err:#}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// 启动远端事件监听：文件监听启动 + 后台消费 agent 事件（fs_changed 触发防抖刷新）。
    pub(super) fn start_remote_events(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.remote.session.clone() else {
            return;
        };
        let workspace = session.workspace.clone();
        let handle = session.workspace.handle.clone();
        let events = handle.events();
        // 启动远端目录监听（失败仅记录日志，不影响连接）
        let task = cx.background_executor().spawn(async move {
            if let Err(err) = workspace.watch() {
                let _ = err;
            }
        });
        cx.spawn(async move |this, cx| {
            let _ = task.await;
            loop {
                // 阻塞接收事件（async_channel 同步 recv 会阻塞，包一层轮询避免卡死后台线程）
                match events.try_recv() {
                    Ok(ev) => {
                        let updated = this.update(cx, |shell, cx| match ev {
                            openstark_remote::client::RemoteEvent::Notice { event, .. }
                                if event == "fs_changed" =>
                            {
                                shell.remote_fs_dirty = true;
                                cx.notify();
                            }
                            _ => {}
                        });
                        if updated.is_err() {
                            break;
                        }
                    }
                    Err(async_channel::TryRecvError::Empty) => {
                        cx.background_executor()
                            .timer(Duration::from_millis(200))
                            .await;
                        if handle.is_closed() {
                            break;
                        }
                    }
                    Err(async_channel::TryRecvError::Closed) => break,
                }
            }
        })
        .detach();
    }

    pub(super) fn disconnect_remote(&mut self, cx: &mut Context<Self>) {
        self.shutdown_remote_lsp();
        self.remote_fs_dirty = false;
        self.remote_fs_last_reload = None;
        if let Some(session) = self.remote.session.take() {
            session.workspace.handle.close();
        }
        self.remote.clear_session();
        self.remote.branch_popover = false;
        self.git.root = None;
        self.git.changes.clear();
        self.git.branches.clear();
        self.git.log.clear();
        self.git.stashes.clear();
        self.git.diff = None;
        self.git.selected_file = None;
        self.git.loaded = false;
        self.git.checked.clear();
        self.git.branch.clear();
        cx.notify();
    }

    pub(super) fn shutdown_remote_lsp(&mut self) {
        for (_, client) in self.remote_lsp.drain() {
            client.stop();
        }
        self.remote_lsp_ready.clear();
        self.remote_docs.clear();
        self.remote_diagnostics.clear();
    }

    pub(super) fn toggle_remote_dir(&mut self, relative: String, cx: &mut Context<Self>) {
        if self.remote.expanded.remove(&relative) {
            cx.notify();
            return;
        }
        let Some(session) = self.remote.session.as_ref().map(|s| s.workspace.clone()) else {
            return;
        };
        let relative_bg = relative.clone();
        let task = cx
            .background_executor()
            .spawn(async move { crate::remote::list_remote_dir(&session, &relative_bg) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                match result {
                    Ok(entries) => {
                        shell.remote.listings.insert(relative.clone(), entries);
                        shell.remote.expanded.insert(relative);
                    }
                    Err(err) => shell.show_toast(format!("读取远端目录失败：{err}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn reload_remote_tree(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.remote.session.as_ref().map(|s| s.workspace.clone()) else {
            return;
        };
        let mut dirs: Vec<String> = vec![String::new()];
        for relative in self.remote.expanded.iter().cloned() {
            if !relative.is_empty() {
                dirs.push(relative);
            }
        }
        let dirs_bg = dirs.clone();
        let task = cx.background_executor().spawn(async move {
            let mut listings = Vec::new();
            for dir in dirs_bg {
                let entries = session.list_dir(&dir)?;
                listings.push((dir, entries));
            }
            let files = session.walk()?;
            Ok::<_, anyhow::Error>((listings, files))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                match result {
                    Ok((listings, files)) => {
                        for (dir, entries) in listings {
                            shell.remote.listings.insert(dir, entries);
                        }
                        shell.remote.files = files;
                    }
                    Err(err) => shell.show_toast(format!("刷新远端文件树失败：{err}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn remote_uri_for_target(&self, target: &RemoteTarget) -> String {
        let root = self
            .remote
            .session
            .as_ref()
            .map(|session| session.connection.path.clone())
            .unwrap_or_else(|| {
                let parent = Path::new(&target.relative)
                    .parent()
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let _ = parent;
                target.connection.path.clone()
            });
        let absolute = crate::remote::remote_absolute(&root, &target.relative);
        openstark_lsp::posix_path_to_uri(&absolute)
    }

    pub(super) fn open_remote_file(&mut self, relative: String, cx: &mut Context<Self>) {
        let Some(session) = self.remote.session.as_ref().map(|s| s.workspace.clone()) else {
            self.show_toast("请先连接远端工作区");
            cx.notify();
            return;
        };
        if let Some(index) = self.tabs.iter().position(|tab| {
            matches!(tab.content, TabContent::Editor { .. })
                && tab
                    .remote
                    .as_ref()
                    .is_some_and(|target| target.relative == relative)
        }) {
            self.active_tab = index;
            self.sync_preview_visibility(cx);
            cx.notify();
            return;
        }
        let relative_bg = relative.clone();
        let task = cx
            .background_executor()
            .spawn(async move { session.read_file(&relative_bg) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                match result {
                    Ok(text) => shell.pending_remote_editor = Some((relative, text)),
                    Err(err) => shell.show_toast(format!("读取远端文件失败：{err}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn open_remote_file_at(
        &mut self,
        relative: String,
        line: usize,
        cx: &mut Context<Self>,
    ) {
        self.pending_remote_line = Some((relative.clone(), line));
        self.open_remote_file(relative, cx);
    }

    pub(super) fn ensure_remote_lsp(
        &mut self,
        kind: openstark_lsp::ServerKind,
        root: &str,
        cx: &mut Context<Self>,
    ) -> Option<lsp_bridge::RemoteLspClient> {
        if let Some(client) = self.remote_lsp.get(&kind) {
            return Some(client.clone());
        }
        let handle = self.remote.session.as_ref()?.workspace.handle.clone();
        let language = kind.language_id().to_owned();
        let client = lsp_bridge::RemoteLspClient::new(handle, root.to_owned(), language);
        self.remote_lsp.insert(kind, client.clone());
        let (tx, rx) = async_channel::unbounded::<()>();
        self.remote_lsp_ready.insert(kind, rx);
        let client_bg = client.clone();
        let root_uri = openstark_lsp::posix_path_to_uri(root);
        let task = cx
            .background_executor()
            .spawn(async move { client_bg.start(Some(root_uri)) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = tx.send_blocking(());
            if let Err(err) = result {
                let _ = this.update(cx, |shell, cx| {
                    shell.remote_lsp.remove(&kind);
                    shell.remote_lsp_ready.remove(&kind);
                    shell.show_toast(format!("远端 LSP 启动失败：{err}"));
                    cx.notify();
                });
            }
        })
        .detach();
        Some(client)
    }

    pub(super) fn poll_remote_lsp(&mut self, cx: &mut Context<Self>) -> bool {
        let clients: Vec<lsp_bridge::RemoteLspClient> = self.remote_lsp.values().cloned().collect();
        let mut changed = false;
        for client in clients {
            for (method, message) in client.drain_notifications() {
                if method == "textDocument/publishDiagnostics" {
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
                    self.remote_diagnostics.insert(uri, diagnostics);
                    changed = true;
                }
            }
        }
        if changed {
            self.apply_lsp_diagnostics(cx);
        }
        changed
    }

    pub(super) fn create_remote_editor(
        &mut self,
        relative: String,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self.remote.session.as_ref().map(|s| s.connection.clone()) else {
            self.show_toast("远端连接已断开");
            cx.notify();
            return;
        };
        let path = PathBuf::from(&relative);
        let language = LanguageKind::from_path(&path);
        let title = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| relative.clone());
        let editor_settings = self.settings.editor.clone();
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language.highlighter_name())
                .tab_size(TabSize {
                    tab_size: editor_settings.tab_size.max(1),
                    hard_tabs: false,
                })
                .soft_wrap(editor_settings.word_wrap)
                .folding(false)
                .indent_guides(false)
                .line_number(false)
                .searchable(false)
                .auto_close(editor_settings.auto_close_brackets)
                .smart_indent(editor_settings.smart_indent)
                .default_value(text.clone())
        });
        state.update(cx, |state, cx| state.focus(window, cx));

        let state_id = state.entity_id();
        let sub = cx.subscribe(&state, move |this: &mut Self, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event
                && let Some(tab) = this.tabs.iter_mut().find(|tab| match &tab.content {
                    TabContent::Editor { state, .. } => state.entity_id() == state_id,
                    TabContent::SplitEditor { left, right, .. } => {
                        left.entity_id() == state_id || right.entity_id() == state_id
                    }
                    _ => false,
                })
            {
                tab.dirty = true;
                let remote = tab.remote.clone();
                let language = match &tab.content {
                    TabContent::Editor { language, .. } => *language,
                    _ => language,
                };
                let text = match &tab.content {
                    TabContent::Editor { state, .. } => state.read(cx).text().to_string(),
                    _ => String::new(),
                };
                if language == LanguageKind::Markdown
                    && tab.md_mode != MdMode::Source
                    && let Some(view) = tab.md_preview.clone()
                {
                    let html = markdown::markdown_to_html(&text);
                    view.update(cx, |view, cx| view.set_html(html, cx));
                }
                if let Some(target) = remote {
                    if let Some(kind) = lsp_bridge::language_to_server(language)
                        && let Some(client) = this.remote_lsp.get(&kind)
                    {
                        let uri = this.remote_uri_for_target(&target);
                        let version = this.remote_docs.entry(uri.clone()).or_insert(1);
                        *version += 1;
                        let _ = client.did_change(&uri, *version, &text);
                    }
                } else if let Some(path) = tab.path.clone()
                    && let Some(kind) = lsp_bridge::language_to_server(language)
                {
                    this.lsp.did_change(kind, &path, &text);
                }
                cx.notify();
            }
        });
        self.subscriptions.push(sub);

        // 远端 LSP：启动并安装 provider，initialize 完成后打开文档
        let remote_target = RemoteTarget {
            connection: connection.clone(),
            relative: relative.clone(),
        };
        if let Some(kind) = lsp_bridge::language_to_server(language) {
            let root = connection.path.clone();
            let uri = {
                let absolute = crate::remote::remote_absolute(&root, &relative);
                openstark_lsp::posix_path_to_uri(&absolute)
            };
            if let Some(client) = self.ensure_remote_lsp(kind, &root, cx) {
                let ready = self.remote_lsp_ready.get(&kind).cloned();
                self.remote_docs.insert(uri.clone(), 1);
                let language_id = kind.language_id().to_owned();
                let client_for_open = client.clone();
                let client_for_install = client.clone();
                let state_for_install = state.clone();
                let uri_for_open = uri.clone();
                let uri_for_install = uri.clone();
                let text_for_open = text.clone();
                cx.spawn(async move |this, cx| {
                    if let Some(ready) = ready {
                        let _ = ready.recv().await;
                    }
                    let _ =
                        client_for_open.did_open(&uri_for_open, &language_id, 1, &text_for_open);
                    let _ = this.update(cx, |_shell, cx| {
                        let (ready_tx, ready_rx) = async_channel::unbounded::<()>();
                        let _ = ready_tx.try_send(());
                        lsp_bridge::install_providers_with(
                            &state_for_install,
                            client_for_install,
                            ready_rx,
                            uri_for_install,
                            cx,
                        );
                    });
                })
                .detach();
            }
        }

        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab {
            id,
            title,
            path: Some(path),
            remote: Some(remote_target),
            dirty: false,
            transient: false,
            md_preview: None,
            md_mode: MdMode::Source,
            word_wrap: None,
            encoding: "UTF-8".to_owned(),
            eol: "LF".to_owned(),
            tab_size: 4,
            content: TabContent::Editor { state, language },
        });
        self.active_tab = self.tabs.len() - 1;
        self.sync_preview_visibility(cx);
        cx.notify();
    }

    pub(super) fn open_remote_terminal(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.remote.session.as_ref().map(|s| s.workspace.clone()) else {
            return;
        };
        let session_id = self.remote.next_pty_id.max(1);
        self.remote.next_pty_id = session_id + 1;
        let rx = session.handle.register_pty(session_id);
        let handle = session.handle.clone();
        let handle_bg = handle.clone();
        let root = session.connection.path.clone();
        let label = session.connection.label_with_project();
        let task = cx
            .background_executor()
            .spawn(async move { handle_bg.pty_open(&root, 110, 30, Some(session_id)) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                match result {
                    Ok(_) => {
                        let view = cx.new(|cx| {
                            let view = TerminalView::remote(110, 30, session_id, handle, rx, label);
                            view.spawn_refresh(cx);
                            view
                        });
                        shell.push_terminal_view(view, "终端 · 远端", cx);
                    }
                    Err(err) => shell.show_toast(format!("打开远端终端失败：{err}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn push_terminal_view(
        &mut self,
        view: Entity<TerminalView>,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| matches!(tab.content, TabContent::Terminal { .. }))
        {
            if let TabContent::Terminal { sessions, active } = &mut self.tabs[index].content {
                sessions.push(view);
                *active = sessions.len() - 1;
            }
            self.active_tab = index;
            self.sync_preview_visibility(cx);
            cx.notify();
            return;
        }
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab {
            id,
            title: title.to_owned(),
            path: None,
            remote: None,
            dirty: false,
            transient: false,
            md_preview: None,
            md_mode: MdMode::Source,
            word_wrap: None,
            encoding: "UTF-8".to_owned(),
            eol: "LF".to_owned(),
            tab_size: 4,
            content: TabContent::Terminal {
                sessions: vec![view],
                active: 0,
            },
        });
        self.active_tab = self.tabs.len() - 1;
        self.sync_preview_visibility(cx);
        cx.notify();
    }

    pub(super) fn remote_git_params(root: &str, extra: serde_json::Value) -> serde_json::Value {
        let mut value = serde_json::json!({ "root": root });
        if let (Some(map), Some(extra)) = (value.as_object_mut(), extra.as_object()) {
            for (key, item) in extra {
                map.insert(key.clone(), item.clone());
            }
        }
        value
    }

    pub(super) fn call_remote_git(
        &mut self,
        method: &'static str,
        extra: serde_json::Value,
        on_done: impl FnOnce(&mut Self, anyhow::Result<serde_json::Value>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.remote.session.as_ref().map(|s| s.workspace.clone()) else {
            return;
        };
        let root = session.connection.path.clone();
        let params = Self::remote_git_params(&root, extra);
        let handle = session.handle.clone();
        let task = cx
            .background_executor()
            .spawn(async move { handle.call(method, params) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                on_done(shell, result);
                shell.refresh_git(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn refresh_remote_git(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.remote.session.as_ref().map(|s| s.workspace.clone()) else {
            return;
        };
        let root = session.connection.path.clone();
        let handle = session.handle.clone();
        self.git.root = Some(PathBuf::from(&root));
        let task = cx.background_executor().spawn(async move {
            let snapshot: openstark_remote::protocol::RemoteSnapshot = serde_json::from_value(
                handle.call("git_snapshot", serde_json::json!({ "root": root }))?,
            )?;
            let branches: Vec<openstark_remote::protocol::RemoteBranch> = serde_json::from_value(
                handle.call("git_branches", serde_json::json!({ "root": root }))?,
            )
            .unwrap_or_default();
            let log: Vec<openstark_remote::protocol::RemoteCommit> = serde_json::from_value(
                handle.call("git_log", serde_json::json!({ "root": root, "limit": 50 }))?,
            )
            .unwrap_or_default();
            let stashes: Vec<openstark_remote::protocol::RemoteStash> = serde_json::from_value(
                handle.call("git_stash_list", serde_json::json!({ "root": root }))?,
            )
            .unwrap_or_default();
            Ok::<_, anyhow::Error>((snapshot, branches, log, stashes))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                match result {
                    Ok((snapshot, branches, log, stashes)) => {
                        shell.git.changes = crate::remote::to_changes(&snapshot.changes);
                        shell.git.branch = snapshot.head_branch.unwrap_or_else(|| "HEAD".into());
                        shell.git.branches = crate::remote::to_branches(&branches);
                        shell.git.log = crate::remote::to_commits(&log);
                        shell.git.stashes = crate::remote::to_stashes(&stashes);
                        shell.git.loaded = true;
                        if shell.git.selected_file.is_none() {
                            shell.git.selected_file = shell
                                .git
                                .changes
                                .first()
                                .map(|change| change.path.to_string_lossy().replace('\\', "/"));
                        }
                        shell.refresh_remote_diff(cx);
                    }
                    Err(_) => {
                        shell.git.changes.clear();
                        shell.git.branch = "未检测到 Git 仓库".into();
                        shell.git.loaded = true;
                        shell.git.diff = None;
                        shell.sync_git_diff_model(None);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn refresh_remote_diff(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.git.selected_file.clone() else {
            self.git.diff = None;
            self.sync_git_diff_model(None);
            return;
        };
        let Some(session) = self.remote.session.as_ref().map(|s| s.workspace.clone()) else {
            return;
        };
        let root = session.connection.path.clone();
        let handle = session.handle.clone();
        let ignore_whitespace = self.git.ignore_whitespace;
        let task = cx.background_executor().spawn(async move {
            let value = handle.call(
                "git_file_diff",
                serde_json::json!({ "root": root, "file": file, "ignore_whitespace": ignore_whitespace }),
            )?;
            let diff: openstark_remote::protocol::RemoteFileDiff = serde_json::from_value(value)?;
            Ok::<_, anyhow::Error>(diff)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                let diff = result.ok().map(|diff| crate::remote::to_file_diff(&diff));
                shell.sync_git_diff_model(diff.as_ref());
                shell.git.diff = diff;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_remote_files_panel(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .text_size(ui_px(12.));
        let root_name = self
            .remote
            .session
            .as_ref()
            .map(|session| {
                Path::new(&session.connection.path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| session.connection.path.clone())
            })
            .unwrap_or_else(|| "远端".into());
        let root_row = h_flex()
            .px(px(12.))
            .py(px(6.))
            .gap(px(6.))
            .items_center()
            .text_color(p.fg)
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().flex_1().child(root_name))
            .child(tool_button(
                "remote-files-new-file",
                IconName::FilePlus,
                p,
                cx.listener(|this, _, window, cx| {
                    this.open_prompt(
                        "新建远端文件（相对工作区路径）",
                        "如 src/NewFile.java",
                        "",
                        PromptAction::RemoteNewFile,
                        window,
                        cx,
                    );
                }),
            ))
            .child(tool_button(
                "remote-files-new-folder",
                IconName::FolderPlus,
                p,
                cx.listener(|this, _, window, cx| {
                    this.open_prompt(
                        "新建远端文件夹（相对工作区路径）",
                        "如 src/new-folder",
                        "",
                        PromptAction::RemoteNewFolder,
                        window,
                        cx,
                    );
                }),
            ))
            .child(tool_button(
                "remote-files-collapse",
                IconName::ListCollapse,
                p,
                cx.listener(|this, _, _, cx| {
                    this.remote.expanded.clear();
                    cx.notify();
                }),
            ))
            .child(tool_button(
                "remote-files-refresh",
                IconName::RefreshCw,
                p,
                cx.listener(|this, _, _, cx| this.reload_remote_tree(cx)),
            ));
        body = body.child(root_row);

        let mut list = div()
            .id("remote-file-tree")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        let rows = self.remote.tree_rows();
        if rows.is_empty() {
            list = list.child(
                div()
                    .px(px(16.))
                    .py(px(8.))
                    .text_color(p.fg_muted)
                    .child("远端目录为空"),
            );
        }
        let changes: Vec<(String, char)> = self
            .git
            .changes
            .iter()
            .map(|change| {
                (
                    change.path.to_string_lossy().replace(['\\', '/'], "/"),
                    change.letter(),
                )
            })
            .collect();
        for (index, row) in rows.into_iter().enumerate() {
            let relative = row.relative.clone();
            let relative_click = relative.clone();
            let relative_rename = relative.clone();
            let relative_delete = relative.clone();
            let is_dir = row.is_dir;
            let expanded = row.expanded;
            let status_letter = if is_dir {
                None
            } else {
                changes
                    .iter()
                    .find(|(file, _)| *file == relative)
                    .map(|(_, letter)| *letter)
            };
            let name_color = status_letter.map(|letter| git_status_color(letter, p));
            let mut row_el = h_flex()
                .id(("remote-tree-row-tree", index))
                .pl(px(12. + row.depth as f32 * 14.))
                .pr(px(8.))
                .py(px(4.))
                .gap(px(6.))
                .items_center()
                .rounded(px(5.))
                .cursor_pointer()
                .text_color(p.fg2)
                .hover(move |style| style.bg(p.hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if is_dir {
                        this.toggle_remote_dir(relative_click.clone(), cx);
                    } else {
                        this.open_remote_file(relative_click.clone(), cx);
                    }
                }));
            if is_dir {
                row_el = row_el
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .with_size(px(13.)),
                    )
                    .child(
                        Icon::new(if expanded {
                            IconName::FolderOpen
                        } else {
                            IconName::Folder
                        })
                        .with_size(px(14.))
                        .text_color(p.accent_text),
                    );
            } else {
                row_el = row_el
                    .child(div().w(px(13.)))
                    .child(file_type_icon(&row.name));
            }
            row_el = row_el.child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when_some(name_color, |this, color| this.text_color(color))
                    .child(row.name.clone()),
            );
            if let Some(letter) = status_letter {
                row_el = row_el.child(
                    div()
                        .text_size(ui_px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(git_status_color(letter, p))
                        .child(letter.to_string()),
                );
            }
            if !is_dir {
                row_el = row_el
                    .child(tool_button(
                        SharedString::from(format!("remote-rename-{index}")),
                        IconName::Pencil,
                        p,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            let initial = relative_rename.clone();
                            this.open_prompt(
                                "重命名远端文件（相对工作区路径）",
                                "新路径",
                                &initial,
                                PromptAction::RemoteRename(relative_rename.clone()),
                                window,
                                cx,
                            );
                        }),
                    ))
                    .child(tool_button(
                        SharedString::from(format!("remote-delete-{index}")),
                        IconName::Trash,
                        p,
                        cx.listener(move |_this, _, window, cx| {
                            cx.stop_propagation();
                            let target = relative_delete.clone();
                            let rx = window.prompt(
                                gpui::PromptLevel::Warning,
                                "删除远端文件？",
                                Some(&format!("{target} 将被永久删除")),
                                &[
                                    gpui::PromptButton::ok("删除"),
                                    gpui::PromptButton::cancel("取消"),
                                ],
                                cx,
                            );
                            cx.spawn(async move |this, cx| {
                                if let Ok(0) = rx.await {
                                    let _ = this.update(cx, |shell, cx| {
                                        let Some(session) = shell.remote.session.clone() else {
                                            return;
                                        };
                                        let workspace = session.workspace.clone();
                                        let task = cx
                                            .background_executor()
                                            .spawn(async move { workspace.delete(&target) });
                                        cx.spawn(async move |this, cx| {
                                            let result = task.await;
                                            let _ = this.update(cx, |shell, cx| {
                                                match result {
                                                    Ok(()) => shell.reload_remote_tree(cx),
                                                    Err(err) => {
                                                        shell.show_toast(format!("删除失败：{err}"))
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                    });
                                }
                            })
                            .detach();
                        }),
                    ));
            }
            list = list.child(row_el);
        }
        body.child(list)
    }

    pub(super) fn render_remote_panel(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .px(px(4.))
            .pt(px(2.))
            .pb(px(8.))
            .gap(px(4.))
            .text_size(ui_px(12.));

        if let Some(error) = self.remote.error.clone() {
            body = body.child(
                div()
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(5.))
                    .bg(p.diff_del_bg)
                    .text_color(p.danger)
                    .text_size(ui_px(11.))
                    .child(error),
            );
        }

        body = body.child(
            div()
                .text_size(ui_px(11.))
                .text_color(p.fg_muted)
                .child("目录"),
        );

        let groups = self
            .remote
            .config
            .grouped()
            .into_iter()
            .map(|(name, items)| (name, items.into_iter().cloned().collect::<Vec<_>>()))
            .collect::<Vec<_>>();
        for (group_index, (group_name, connections)) in groups.into_iter().enumerate() {
            let collapsed = self.remote.collapsed.contains(&group_name);
            let group_toggle = group_name.clone();
            body = body.child(
                div()
                    .id(("remote-group", group_index))
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .pl(px(2.))
                    .pr(px(4.))
                    .h(px(22.))
                    .rounded(px(3.))
                    .cursor_pointer()
                    .text_size(ui_px(12.))
                    .text_color(p.fg2)
                    .hover(move |style| style.bg(p.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.remote.collapsed.remove(&group_toggle) {
                            this.remote.collapsed.insert(group_toggle.clone());
                        }
                        cx.notify();
                    }))
                    .child(
                        Icon::new(if collapsed {
                            IconName::ChevronRight
                        } else {
                            IconName::ChevronDown
                        })
                        .with_size(px(12.)),
                    )
                    .child(folder_icon(FolderKind::Normal, p))
                    .child(div().flex_1().child(group_name.clone()))
                    .child(
                        div()
                            .text_size(ui_px(11.))
                            .text_color(p.fg_muted)
                            .child(connections.len().to_string()),
                    ),
            );
            if collapsed {
                continue;
            }
            for (index, connection) in connections.into_iter().enumerate() {
                let name = connection.name.clone();
                let kind = connection.kind.label();
                let connected = self
                    .remote
                    .session
                    .as_ref()
                    .is_some_and(|session| session.connection.name == connection.name);
                let connecting = self
                    .remote
                    .connecting
                    .as_deref()
                    .is_some_and(|target| target == connection.name);
                let connection_click = connection.clone();
                let connection_edit = connection.clone();
                body = body.child(
                    div()
                        .id(("remote-connection", group_index * 100 + index))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(if connected { p.row_selected } else { p.surface })
                        .text_color(p.fg)
                        .hover(move |style| style.bg(p.hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.request_connect_remote(connection_click.clone(), cx);
                        }))
                        .child(
                            Icon::new(if connecting {
                                IconName::RefreshCw
                            } else {
                                IconName::Server
                            })
                            .with_size(px(14.)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .text_size(ui_px(11.))
                                .text_color(p.fg_muted)
                                .child(if connecting { "连接中…" } else { kind }),
                        )
                        .child(tool_button(
                            SharedString::from(format!("remote-edit-{group_index}-{index}")),
                            IconName::Pencil,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.open_connect_form(Some(connection_edit.clone()), window, cx);
                            }),
                        )),
                );
            }
        }

        body = body.child(
            div()
                .id("remote-new-connection")
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .py(px(6.))
                .rounded(px(5.))
                .bg(p.surface2)
                .cursor_pointer()
                .hover(move |style| style.bg(p.hover))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_connect_form(None, window, cx);
                }))
                .child("＋ 新建连接"),
        );

        body = body.child(
            h_flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_size(ui_px(11.))
                        .text_color(p.fg_muted)
                        .child("工作区"),
                )
                .when(self.remote.session.is_some(), |this| {
                    this.child(
                        h_flex()
                            .gap(px(4.))
                            .child(
                                div()
                                    .id("remote-new-terminal")
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded(px(5.))
                                    .bg(p.surface2)
                                    .text_size(ui_px(11.))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_remote_terminal(cx);
                                    }))
                                    .child("终端"),
                            )
                            .child(
                                div()
                                    .id("remote-disconnect")
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded(px(5.))
                                    .bg(p.surface2)
                                    .text_size(ui_px(11.))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.disconnect_remote(cx);
                                    }))
                                    .child("断开"),
                            ),
                    )
                }),
        );

        if let Some(session) = self.remote.session.clone() {
            let root_name = Path::new(&session.connection.path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| session.connection.path.clone());
            body = body.child(
                div()
                    .px(px(6.))
                    .text_color(p.fg_muted)
                    .text_size(ui_px(11.))
                    .child(root_name),
            );
            let mut tree = div()
                .id("remote-tree")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .gap(px(1.))
                .overflow_y_scroll();
            let rows = self.remote.tree_rows();
            if rows.is_empty() {
                tree = tree.child(
                    div()
                        .px(px(6.))
                        .py(px(4.))
                        .text_color(p.fg_muted)
                        .child("目录为空"),
                );
            }
            for (index, row) in rows.into_iter().enumerate() {
                let relative = row.relative.clone();
                let is_dir = row.is_dir;
                let expanded = row.expanded;
                tree = tree.child(
                    div()
                        .id(("remote-tree-row", index))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .pl(px(6. + row.depth as f32 * 14.))
                        .pr(px(6.))
                        .py(px(3.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .hover(move |style| style.bg(p.hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if is_dir {
                                this.toggle_remote_dir(relative.clone(), cx);
                            } else {
                                this.open_remote_file(relative.clone(), cx);
                            }
                        }))
                        .child(
                            Icon::new(if is_dir {
                                if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                }
                            } else {
                                IconName::File
                            })
                            .with_size(px(12.))
                            .text_color(if is_dir {
                                p.accent_text
                            } else {
                                p.fg_muted
                            }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(row.name.clone()),
                        ),
                );
            }
            body = body.child(tree);
        } else {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .px(px(8.))
                    .py(px(10.))
                    .rounded(px(7.))
                    .bg(p.surface)
                    .child(
                        div()
                            .text_color(p.fg)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("尚未连接"),
                    )
                    .child(
                        div()
                            .text_color(p.fg_muted)
                            .text_size(ui_px(11.))
                            .child("选择一个已保存连接，或新建 SSH / WSL 连接以打开远端工作区。"),
                    ),
            );
        }
        body
    }

    pub(super) fn render_connect_dialog(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let form = self.remote.form.clone().unwrap_or_default();
        let kind_button = |id: &'static str,
                           label: &'static str,
                           kind: openstark_remote::RemoteKind,
                           active: bool,
                           p: Palette,
                           cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .flex_1()
                .py(px(6.))
                .rounded(px(5.))
                .text_size(ui_px(12.))
                .cursor_pointer()
                .bg(if active { p.surface } else { p.surface2 })
                .text_color(if active { p.fg } else { p.fg_muted })
                .when(active, |this| this.font_weight(FontWeight::SEMIBOLD))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let mut next = this.read_connect_form(cx);
                    next.set_kind(kind);
                    this.set_connect_form(next, window, cx);
                }))
                .child(label)
        };
        let field = |label: &'static str,
                     input: gpui::AnyElement,
                     hint: Option<&'static str>,
                     p: Palette| {
            let mut column = div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(ui_px(11.))
                        .text_color(p.fg_muted)
                        .child(label),
                )
                .child(input);
            if let Some(hint) = hint {
                column = column.child(
                    div()
                        .text_size(ui_px(11.))
                        .text_color(p.fg_muted)
                        .child(hint),
                );
            }
            column
        };
        let ssh_hint =
            "首次连接会把 openstark-agent 上传到 ~/.openstark/bin/，并校验版本与 sha256。";
        let wsl_hint = "优先经 /mnt/ 直接运行本地安装目录内的 openstark-agent，不产生上传。";
        let mut dialog = div()
            .id("connect-dialog")
            .w(px(480.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(7.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .child(
                div()
                    .text_size(ui_px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("连接到远程"),
            )
            .child(
                h_flex()
                    .gap(px(6.))
                    .child(kind_button(
                        "connect-kind-ssh",
                        "SSH 主机",
                        openstark_remote::RemoteKind::Ssh,
                        form.kind == openstark_remote::RemoteKind::Ssh,
                        p,
                        cx,
                    ))
                    .child(kind_button(
                        "connect-kind-wsl",
                        "WSL 发行版",
                        openstark_remote::RemoteKind::Wsl,
                        form.kind == openstark_remote::RemoteKind::Wsl,
                        p,
                        cx,
                    )),
            )
            .child(field(
                "主机 / 发行版",
                Input::new(&self.remote_host_input).into_any_element(),
                Some(if form.kind == openstark_remote::RemoteKind::Ssh {
                    ssh_hint
                } else {
                    wsl_hint
                }),
                p,
            ))
            .child(field(
                "远端目录",
                Input::new(&self.remote_path_input).into_any_element(),
                None,
                p,
            ))
            .child(field(
                "SSH 私钥（可选）",
                Input::new(&self.remote_identity_input).into_any_element(),
                None,
                p,
            ))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(div().flex_1().child(field(
                        "显示名称（可选）",
                        Input::new(&self.remote_name_input).into_any_element(),
                        None,
                        p,
                    )))
                    .child(div().w(px(110.)).child(field(
                        "端口（SSH）",
                        Input::new(&self.remote_port_input).into_any_element(),
                        None,
                        p,
                    ))),
            )
            .child(field(
                "分组",
                Input::new(&self.remote_group_input).into_any_element(),
                None,
                p,
            ));
        if let Some(error) = &self.remote.error {
            dialog = dialog.child(
                div()
                    .text_size(ui_px(11.))
                    .text_color(p.danger)
                    .child(error.clone()),
            );
        }
        dialog = dialog.child(
            h_flex()
                .justify_end()
                .gap(px(8.))
                .child(
                    div()
                        .id("connect-cancel")
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .bg(p.surface2)
                        .text_size(ui_px(12.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.remote.form = None;
                            cx.notify();
                        }))
                        .child("取消"),
                )
                .child(
                    div()
                        .id("connect-submit")
                        .px(px(14.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .bg(p.accent)
                        .text_color(gpui::white())
                        .text_size(ui_px(12.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.submit_connect_form(cx);
                        }))
                        .child("连接"),
                ),
        );
        div()
            .id("connect-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(90.))
            .bg(p.overlay)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.remote.form = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(dialog),
            )
    }

    pub(super) fn is_remote_session(&self) -> bool {
        self.remote.session.is_some()
    }
}
