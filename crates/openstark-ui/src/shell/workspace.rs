use super::*;

/// 待确认的操作。
#[derive(Clone)]
pub(super) struct ConfirmRequest {
    pub(super) title: &'static str,
    pub(super) message: String,
    pub(super) action: ConfirmAction,
    /// 可选第二操作（如更新项目时的「变基」）。
    pub(super) alternate: Option<(&'static str, ConfirmAction)>,
    /// 是否以单选形式在 `action` 与 `alternate` 间二选一（如更新项目的合并 / 变基）。
    pub(super) choose: bool,
}

impl ConfirmRequest {
    pub(super) fn new(title: &'static str, message: String, action: ConfirmAction) -> Self {
        Self {
            title,
            message,
            action,
            alternate: None,
            choose: false,
        }
    }
}

#[derive(Clone)]
pub(super) enum ConfirmAction {
    ReplaceAll,
    /// 签出分支。
    CheckoutBranch(String),
    /// 删除分支。
    DeleteBranch(String),
    /// 回滚文件变更。
    RollbackFile(String),
    /// 合并分支进当前分支。
    MergeBranch(String),
    /// 执行 git 子命令（推送 / 拉入 / 变基等）。
    GitCommand(Vec<String>),
    /// 数据库：删除分组。
    DeleteDbGroup(String),
    /// 数据库：删除连接。
    DeleteDbConnection(String),
}

/// 输入弹层（新建文件/文件夹、重命名、新建分支）。
#[derive(Debug, Clone)]
pub(super) enum PromptAction {
    NewFile(String),
    NewFolder(String),
    Rename(PathBuf),
    NewBranch,
    LspRename,
    Shortcut(crate::settings::ShortcutAction),
    KnowledgeNewNote,
    KnowledgeRenameNote(String),
    RemoteNewFile,
    RemoteNewFolder,
    RemoteRename(String),
    RemoteNewBranch,
    GitLogSearch,
    BrowserNavigate(usize),
    NewBranchFrom(String),
    CheckoutRef,
    /// 数据库：新建分组（父分组 id，空串为顶层）。
    DbNewGroup(String),
    /// 数据库：重命名分组。
    DbRenameGroup(String),
}

/// 轻量输入弹层的状态。
#[derive(Debug, Clone)]
pub(super) struct InputPrompt {
    pub(super) title: SharedString,
    pub(super) action: PromptAction,
}

impl AppShell {
    pub(super) fn prompt_open_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("打开文件夹".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(root) = paths.into_iter().next()
            {
                let _ = this.update(cx, |shell, cx| {
                    shell.request_open_folder(root, cx);
                });
            }
        })
        .detach();
    }

    /// 打开文件到编辑器标签（已打开则切换）。
    ///
    /// `transient` 为 true 时作为临时标签打开（单击文件树）；已有临时标签时复用。
    pub fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_with(path, false, window, cx);
    }

    pub(super) fn open_file_with(
        &mut self,
        path: PathBuf,
        transient: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.tabs.iter().position(|tab| {
            tab.path.as_deref() == Some(path.as_path())
                && matches!(tab.content, TabContent::Editor { .. })
        }) {
            if !transient {
                self.tabs[index].transient = false;
            }
            self.active_tab = index;
            self.sync_preview_visibility(cx);
            self.focus_editor(window, cx);
            cx.notify();
            return;
        }
        // 图片等二进制文件不按文本读取，直接交给预览打开
        if openstark_preview::markdown::preview_kind(&path) == Some(PreviewKind::Image) {
            self.open_preview_for_path(path, PreviewKind::Image, window, cx);
            return;
        }
        // 自动判定字符集（BOM → 严格 UTF-8 → GBK → UTF-16LE），避免 GBK 文件打开即乱码；
        // 若该文件此前手动选过字符集，则沿用记录值
        let hint = self.encoding_hint_for(&path);
        let Ok(decoded) = crate::text_io::read_text(&path, &hint) else {
            self.show_toast(format!("无法打开文件：{}", path.display()));
            cx.notify();
            return;
        };
        let text = decoded.text;
        // 空白文件无法靠内容判定，采用工作区配置的默认字符集与换行符；非空文件按内容识别
        let (default_encoding, default_eol) = if text.trim().is_empty() {
            self.default_file_encoding()
        } else {
            (decoded.encoding, decoded.eol)
        };
        let detect_eol = default_eol;
        let detect_encoding = default_encoding;
        let degraded = crate::editor::should_degrade_highlight(&text);
        let language = if degraded {
            LanguageKind::Plain
        } else {
            LanguageKind::from_path(&path)
        };
        if degraded {
            self.show_toast("大文件已降级为纯文本模式（关闭语法高亮）");
        }
        let title = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let editor_settings = self.settings.editor.clone();
        let wrap_default = self
            .tabs
            .get(self.active_tab)
            .map(|tab| tab.effective_word_wrap(editor_settings.word_wrap))
            .unwrap_or(editor_settings.word_wrap);
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language.highlighter_name())
                .tab_size(TabSize {
                    tab_size: editor_settings.tab_size.max(1),
                    hard_tabs: false,
                })
                .soft_wrap(wrap_default)
                .folding(false)
                .indent_guides(false)
                .line_number(false)
                .searchable(false)
                .auto_close(editor_settings.auto_close_brackets)
                .smart_indent(editor_settings.smart_indent)
                .default_value(text.clone())
        });
        state.update(cx, |state, cx| state.focus(window, cx));

        // 订阅编辑变更：按编辑器实体定位对应标签，更新脏标记并通知 LSP
        let state_id = state.entity_id();
        let sub = cx.subscribe(&state, move |this: &mut Self, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event
                && let Some(tab) = this.tabs.iter_mut().find(|tab| match &tab.content {
                    TabContent::Editor { state, .. } => state.entity_id() == state_id,
                    _ => false,
                })
            {
                tab.dirty = true;
                if let (Some(path), TabContent::Editor { state, language }) =
                    (tab.path.clone(), &tab.content)
                    && let Some(kind) = lsp_bridge::language_to_server(*language)
                {
                    let text = state.read(cx).text().to_string();
                    this.lsp.did_change(kind, &path, &text);
                }
                cx.notify();
            }
        });
        self.subscriptions.push(sub);

        // LSP：启动服务器并安装 provider
        let lsp_overrides = self.effective_lsp();
        if let Some((kind, _uri)) =
            lsp_bridge::sync_document_open(&mut self.lsp, language, &path, &text, &lsp_overrides)
            && let Some((client, ready)) = lsp_bridge::server_handle(&self.lsp, kind)
        {
            lsp_bridge::install_providers(&state, client, ready, path.clone(), cx);
        } else if lsp_bridge::language_to_server(language).is_some()
            && !self.lsp_missing_notified.contains(&language)
        {
            // 同一语言只在首次打开文件时提示一次，避免每次切文件都弹
            self.lsp_missing_notified.push(language);
            if let Some(kind) = lsp_bridge::language_to_server(language)
                && let Some(reason) = self.lsp.failure(kind)
            {
                self.show_toast(format!("{}：{reason}", kind.display_name()));
            } else {
                self.show_toast("未检测到该语言的语言服务器");
            }
        }

        let id = self.next_tab_id;
        self.next_tab_id += 1;
        // 临时标签只保留一个：打开新文件时替换已有临时标签（不重复占用标签栏）。
        let replaced = if transient {
            self.tabs
                .iter()
                .position(|tab| tab.transient && matches!(tab.content, TabContent::Editor { .. }))
        } else {
            None
        };
        // 记住非 UTF-8 文件的字符集：纯 ASCII 文件两种解码都成立，重开时靠记录保持一致
        if !detect_encoding.eq_ignore_ascii_case("UTF-8") {
            self.remember_encoding_for(&path, &detect_encoding);
        }
        let tab = Tab {
            id,
            title,
            path: Some(path),
            remote: None,
            dirty: false,
            transient,
            md_preview: None,
            md_mode: MdMode::Source,
            word_wrap: None,
            encoding: detect_encoding,
            eol: detect_eol,
            tab_size: self.effective_tab_size(),
            content: TabContent::Editor { state, language },
        };
        match replaced {
            Some(index) => {
                self.tabs[index] = tab;
                self.active_tab = index;
            }
            None => {
                self.tabs.push(tab);
                self.active_tab = self.tabs.len() - 1;
            }
        }
        self.sync_preview_visibility(cx);
        self.persist_session();
        cx.notify();
    }

    pub(super) fn save_active(&mut self, cx: &mut Context<Self>) {
        self.save_tab(self.active_tab, cx);
    }

    pub(super) fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        if self.tabs[index].dirty {
            let title = self.tabs[index].title.clone();
            let rx = window.prompt(
                gpui::PromptLevel::Warning,
                "文件未保存",
                Some(&format!("{title} 有未保存的修改。")),
                &[
                    gpui::PromptButton::Ok("保存并关闭".into()),
                    gpui::PromptButton::Other("放弃修改".into()),
                    gpui::PromptButton::cancel("取消"),
                ],
                cx,
            );
            cx.spawn(async move |this, cx| {
                if let Ok(choice) = rx.await {
                    let _ = this.update(cx, |shell, cx| match choice {
                        0 => {
                            shell.save_tab(index, cx);
                            shell.force_close_tab(index, cx);
                        }
                        1 => shell.force_close_tab(index, cx),
                        _ => {}
                    });
                }
            })
            .detach();
            return;
        }
        self.force_close_tab(index, cx);
    }

    pub(super) fn force_close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(index);
        // 通知 LSP 关闭文档
        if let (Some(path), TabContent::Editor { language, .. }) = (tab.path, &tab.content)
            && let Some(kind) = lsp_bridge::language_to_server(*language)
        {
            if let Some(target) = &tab.remote {
                let uri = self.remote_uri_for_target(target);
                if let Some(client) = self.remote_lsp.get(&kind) {
                    let _ = client.did_close(&uri);
                }
                self.remote_docs.remove(&uri);
                self.remote_diagnostics.remove(&uri);
            } else {
                self.lsp.did_close(kind, &path);
            }
        }
        if self.tabs.is_empty() {
            self.active_tab = 0;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if self.active_tab > index {
            self.active_tab -= 1;
        }
        if self.find.open {
            self.sync_find_bar(cx);
        }
        self.sync_preview_visibility(cx);
        self.persist_session();
        cx.notify();
    }

    pub(super) fn save_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        let Some(path) = tab.path.clone() else {
            return;
        };
        let text = match &tab.content {
            TabContent::Editor { state, .. } => state.read(cx).text().to_string(),
            TabContent::SplitEditor { left, .. } => left.read(cx).text().to_string(),
            _ => return,
        };
        if let Some(target) = tab.remote.clone() {
            let Some(session) = self
                .remote
                .session
                .clone()
                .filter(|session| session.connection.name == target.connection.name)
            else {
                self.show_toast("远端连接已断开，无法保存");
                cx.notify();
                return;
            };
            let relative = target.relative.clone();
            let workspace = session.workspace.clone();
            let task = cx
                .background_executor()
                .spawn(async move { workspace.write_file(&relative, &text) });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |shell, cx| {
                    match result {
                        Ok(()) => {
                            if let Some(tab) = shell.tabs.get_mut(index) {
                                tab.dirty = false;
                            }
                        }
                        Err(err) => shell.show_toast(format!("保存失败：{err}")),
                    }
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let encoding = tab.encoding.clone();
        let crlf = tab.eol == "CRLF";
        match crate::text_io::write_text(&path, &text, &encoding, crlf) {
            Ok(()) => {
                tab.dirty = false;
                if let Some(name) = path.file_name() {
                    tab.title = name.to_string_lossy().into_owned();
                }
            }
            Err(err) => self.show_toast(format!("保存失败：{err}")),
        }
        cx.notify();
    }

    pub(super) fn switch_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        self.active_tab = index;
        self.sync_preview_visibility(cx);
        if self.panel == Panel::Outline {
            self.outline_path = None;
            self.refresh_outline(cx);
        }
        if self.find.open {
            self.sync_find_bar(cx);
        } else {
            self.focus_editor(window, cx);
        }
        cx.notify();
    }

    /// 关闭除指定下标外的全部标签。
    pub(super) fn close_other_tabs(
        &mut self,
        keep: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut index = self.tabs.len();
        while index > 0 {
            index -= 1;
            if index != keep {
                self.close_tab(index, window, cx);
            }
        }
    }

    /// 状态栏语言服务器按钮：运行中点击停止，已停止点击启动，未检测到服务器时不显示。
    pub(super) fn toggle_status_lsp(
        &mut self,
        kind: openstark_lsp::ServerKind,
        cx: &mut Context<Self>,
    ) {
        if self.lsp.has_server(kind) {
            self.lsp.stop_server(kind);
            cx.notify();
            return;
        }
        let overrides = self.effective_lsp();
        let Some((state, language, path, _, _)) = self.active_editor(cx) else {
            return;
        };
        let text = state.read(cx).text().to_string();
        if lsp_bridge::sync_document_open(&mut self.lsp, language, &path, &text, &overrides)
            .is_some()
            && let Some((client, ready)) = lsp_bridge::server_handle(&self.lsp, kind)
        {
            lsp_bridge::install_providers(&state, client, ready, path, cx);
        } else {
            self.show_toast("未检测到该语言的语言服务器");
        }
        cx.notify();
    }

    /// 切换当前标签的自动换行（仅当前文件，状态栏开关与编辑器头部开关共用）。
    pub(super) fn toggle_word_wrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        let global = self.settings.editor.word_wrap;
        let next = !tab.effective_word_wrap(global);
        tab.word_wrap = Some(next);
        if next == global {
            tab.word_wrap = None;
        }
        let target = match &tab.content {
            TabContent::Editor { state, .. } => Some(state.clone()),
            TabContent::SplitEditor { left, .. } => Some(left.clone()),
            _ => None,
        };
        if let Some(state) = target {
            state.update(cx, |state, cx| {
                state.set_soft_wrap(next, window, cx);
            });
        }
        cx.notify();
    }

    /// 关闭指定下标右侧的全部标签。
    pub(super) fn close_tabs_right(
        &mut self,
        from: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut index = self.tabs.len();
        while index > from + 1 {
            index -= 1;
            self.close_tab(index, window, cx);
        }
    }

    /// 关闭全部标签。
    pub(super) fn close_all_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut index = self.tabs.len();
        while index > 0 {
            index -= 1;
            self.close_tab(index, window, cx);
        }
    }

    pub(super) fn open_preview_for_path(
        &mut self,
        path: PathBuf,
        kind: PreviewKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = format!(
            "{} ⤢",
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "预览".into())
        );
        let html = match kind {
            PreviewKind::Markdown => {
                let Ok(source) = std::fs::read_to_string(&path) else {
                    self.show_toast("无法读取 Markdown 文件");
                    return;
                };
                markdown::markdown_to_html(&source)
            }
            PreviewKind::Html => {
                let Ok(source) = std::fs::read_to_string(&path) else {
                    self.show_toast("无法读取 HTML 文件");
                    return;
                };
                markdown::html_preview_document(&source)
            }
            PreviewKind::Image => {
                let Ok(image) = markdown::load_image(&path) else {
                    self.show_toast("无法读取图片文件");
                    return;
                };
                markdown::image_preview_document(&image, 1.0)
            }
        };
        let fallback = if kind == PreviewKind::Markdown {
            std::fs::read_to_string(&path)
                .map(|source| markdown::markdown_plain_text(&source))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let user_data_dir = self
            .data_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("data"))
            .join("cache")
            .join("webview2");
        let dark = self.dark;
        let view = cx.new(|_| {
            let mut view = PreviewView::new(html, user_data_dir);
            view.set_fallback(fallback);
            view
        });
        view.update(cx, |view, _| {
            view.set_dark(dark);
            view.set_active(true);
        });
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab {
            id,
            title,
            path: Some(path),
            remote: None,
            dirty: false,
            transient: false,
            md_preview: None,
            md_mode: MdMode::Preview,
            word_wrap: None,
            encoding: "UTF-8".to_owned(),
            eol: "LF".to_owned(),
            tab_size: 4,
            content: TabContent::Preview {
                view,
                kind,
                zoom: 1.0,
                locked: false,
                show_source: false,
                md_mode: MdMode::Preview,
            },
        });
        self.active_tab = self.tabs.len() - 1;
        // 隐藏其它预览标签的 WebView2 子窗口，避免遮挡
        let active = self.active_tab;
        for (i, tab) in self.tabs.iter().enumerate() {
            if i != active
                && let TabContent::Preview { view, .. } = &tab.content
            {
                view.update(cx, |view, _| view.set_active(false));
            }
        }
        let _ = window;
        cx.notify();
    }

    pub(super) fn confirm_dialog_close(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        self.confirm_choice = false;
        cx.notify();
    }

    pub(super) fn confirm_dialog_accept(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.confirm.take() else {
            return;
        };
        let choose_alternate = request.choose && self.confirm_choice;
        let action = if choose_alternate {
            request
                .alternate
                .map(|(_, action)| action)
                .unwrap_or(request.action)
        } else {
            request.action
        };
        self.confirm_choice = false;
        match action {
            ConfirmAction::ReplaceAll => self.run_replace_all(cx),
            ConfirmAction::CheckoutBranch(name) => self.do_checkout_branch_action(name, cx),
            ConfirmAction::DeleteBranch(name) => self.git_cli_action(&["branch", "-D", &name], cx),
            ConfirmAction::RollbackFile(file) => self.git_rollback_file(file, cx),
            ConfirmAction::MergeBranch(name) => self.git_merge_branch_action(name, cx),
            ConfirmAction::GitCommand(args) => {
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                self.git_cli_action(&refs, cx);
            }
            ConfirmAction::DeleteDbGroup(id) => self.db_delete_group(&id, cx),
            ConfirmAction::DeleteDbConnection(id) => self.db_delete_connection(&id, cx),
        }
        cx.notify();
    }

    /// 状态栏下拉触发器：`kind` 为 0 缩进 / 1 字符集 / 2 换行符。
    pub(super) fn render_status_dropdown_trigger(
        &mut self,
        id: &'static str,
        label: String,
        kind: u8,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.status_dropdown == Some(kind);
        div()
            .id(id)
            .flex()
            .items_center()
            .h(px(20.))
            .gap(px(5.))
            .px(px(6.))
            .rounded(px(3.))
            .cursor_pointer()
            .text_color(p.fg2)
            .when(open, |this| this.bg(p.tint).text_color(p.accent_text))
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.status_dropdown = if this.status_dropdown == Some(kind) {
                    None
                } else {
                    Some(kind)
                };
                this.memory_panel_open = false;
                cx.notify();
            }))
            .child(label)
    }

    /// 状态栏下拉弹层（在根容器绘制，位于内容与预览之上）。
    pub(super) fn render_status_dropdown(
        &self,
        p: Palette,
        kind: u8,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (items, active) = match kind {
            0 => (
                vec!["2", "4", "8"],
                self.tabs
                    .get(self.active_tab)
                    .map(|tab| tab.tab_size)
                    .unwrap_or(self.effective_tab_size())
                    .to_string(),
            ),
            1 => (
                vec!["UTF-8", "GBK", "UTF-16LE"],
                self.status_encoding.clone(),
            ),
            _ => (
                vec!["LF · Linux", "CRLF · Windows"],
                if self.status_eol == "CRLF" {
                    "CRLF · Windows".to_owned()
                } else {
                    "LF · Linux".to_owned()
                },
            ),
        };
        let mut menu = div()
            .id("status-dropdown")
            .absolute()
            .bottom(px(STATUS_HEIGHT + 4.))
            .right(px(if kind == 2 {
                150.
            } else if kind == 1 {
                210.
            } else {
                270.
            }))
            .min_w(px(120.))
            .p(px(4.))
            .rounded(px(7.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border_strong)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(1.))
            .occlude();
        for item in items {
            let selected = item == active;
            let value = item.to_owned();
            menu = menu.child(
                div()
                    .id(SharedString::from(format!("status-option-{kind}-{item}")))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(5.))
                    .text_size(ui_px(12.))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_color(if selected { p.fg } else { p.fg2 })
                    .when(selected, |this| this.bg(p.row_selected))
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.apply_status_choice(kind, &value);
                        this.status_dropdown = None;
                        cx.notify();
                    }))
                    .child(item),
            );
        }
        menu
    }

    /// 应用状态栏选择（仅当前文件，立即生效）。
    pub(super) fn apply_status_choice(&mut self, kind: u8, value: &str) {
        // 换行符下拉带平台标注，落库时还原为 LF / CRLF
        let value = if kind == 2 {
            if value.starts_with("CRLF") {
                "CRLF"
            } else {
                "LF"
            }
        } else {
            value
        };
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        match kind {
            0 => tab.tab_size = value.parse().unwrap_or(4),
            1 => {
                // 重新按新字符集解码磁盘内容，纠正乱码显示
                tab.encoding = value.to_owned();
                if let Some(path) = tab.path.clone()
                    && !tab.dirty
                    && tab.remote.is_none()
                    && let Ok(decoded) = crate::text_io::read_text(&path, value)
                {
                    tab.eol = decoded.eol;
                    self.pending_reload_text = Some(decoded.text);
                }
                // 记住该文件使用的字符集，重开时沿用
                if let Some(path) = self
                    .tabs
                    .get(self.active_tab)
                    .and_then(|tab| tab.path.clone())
                {
                    self.remember_encoding_for(&path, value);
                }
            }
            _ => tab.eol = value.to_owned(),
        }
    }

    pub(super) fn render_activity(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dark = self.dark;
        // 原型 v2：工具栏顶部 34×34 按钮内嵌 28×28 应用图标（圆角 6），整块即专注模式入口。
        let logo = div()
            .id("focus-enter")
            .flex()
            .items_center()
            .justify_center()
            .size(px(34.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(move |style| style.opacity(0.85))
            .on_click(cx.listener(|this, _, window, cx| {
                this.focus_mode = true;
                this.focus_handle.focus(window, cx);
                cx.notify();
            }))
            .tooltip(|window, cx| Tooltip::new("专注模式").build(window, cx))
            .child(gpui::img(app_icon_image(dark)).size(px(28.)));

        let mut column = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .w(px(ACTIVITY_WIDTH))
            .h_full()
            .px(px(9.))
            .pt(px(10.))
            .pb(px(8.))
            .border_r_1()
            .border_color(p.border)
            .flex_shrink_0()
            .child(logo)
            .child(
                // 分隔符：22×1 细线，上下留白 4px，整块区域可拖动窗口
                div()
                    .w(px(ACTIVITY_WIDTH))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .py(px(4.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(div().w(px(22.)).h(px(1.)).bg(p.border)),
            );

        // 原型 v2 工具栏顺序：资源管理器 / 大纲 / 搜索 / 源代码管理 / 知识库 / 数据库 / 连接；
        // 任务与问题面板不占工具栏入口（由状态栏问题计数、主菜单与命令面板打开）。
        let panels = [
            Panel::Files,
            Panel::Outline,
            Panel::Search,
            Panel::Git,
            Panel::Knowledge,
            Panel::Database,
            Panel::Remote,
        ];
        let git_change_count = self.git.changes.len();
        for panel in panels {
            let active = self.panel == panel && self.side_open;
            let id = match panel {
                Panel::Files => "act-files",
                Panel::Outline => "act-outline",
                Panel::Search => "act-search",
                Panel::Git => "act-git",
                Panel::Knowledge => "act-knowledge",
                Panel::Database => "act-database",
                Panel::Remote => "act-connections",
                _ => "act-other",
            };
            let mut button = div()
                .id(id)
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(if active { p.accent_text } else { p.fg_muted })
                .when(active, |this| this.bg(p.tint))
                .hover(move |style| {
                    if active {
                        style
                    } else {
                        style.bg(p.hover).text_color(p.fg)
                    }
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.notifications_open = false;
                    this.handle_toggle_panel(panel, window, cx)
                }))
                .tooltip(move |window, cx| Tooltip::new(panel.title()).build(window, cx))
                .child(panel_icon(panel));
            if panel == Panel::Git && git_change_count > 0 {
                button = button.child(
                    div()
                        .absolute()
                        .top(px(1.))
                        .right(px(1.))
                        .min_w(px(15.))
                        .h(px(15.))
                        .px(px(3.))
                        .rounded(px(8.))
                        .bg(p.danger)
                        .text_color(gpui::white())
                        .text_size(ui_px(10.))
                        .font_weight(FontWeight::BOLD)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(if git_change_count > 9 {
                            "9+".to_owned()
                        } else {
                            git_change_count.to_string()
                        }),
                );
            }
            column = column.child(button);
        }

        column = column.child(div().flex_1());

        // 终端：位于底部（分隔符上方）
        let terminal_active = self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| matches!(tab.content, TabContent::Terminal { .. }));
        column = column.child(
            div()
                .id("act-terminal")
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(if terminal_active {
                    p.accent_text
                } else {
                    p.fg_muted
                })
                .when(terminal_active, |this| this.bg(p.tint))
                .hover(move |style| {
                    if terminal_active {
                        style
                    } else {
                        style.bg(p.hover).text_color(p.fg)
                    }
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    this.notifications_open = false;
                    this.open_terminal(window, cx)
                }))
                .tooltip(|window, cx| Tooltip::new("终端").build(window, cx))
                .child(Icon::new(IconName::SquareTerminal).with_size(px(21.))),
        );
        column = column.child(
            div()
                .w(px(ACTIVITY_WIDTH))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .py(px(4.))
                .child(div().w(px(22.)).h(px(1.)).bg(p.border)),
        );

        // 通知中心：显示未读数量徽标
        let notification_count = self.notifications.len();
        let notifications_open = self.notifications_open;
        column = column.child(
            div()
                .id("act-notifications")
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(if notifications_open {
                    p.accent_text
                } else {
                    p.fg_muted
                })
                .when(notifications_open, |this| this.bg(p.tint))
                .hover(move |style| {
                    if notifications_open {
                        style
                    } else {
                        style.bg(p.hover).text_color(p.fg)
                    }
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.notifications_open = !this.notifications_open;
                    this.menu_open = false;
                    this.sync_preview_visibility(cx);
                    cx.notify();
                }))
                .tooltip(|window, cx| Tooltip::new("通知").build(window, cx))
                .child(Icon::new(IconName::Bell).with_size(px(21.)))
                .when(notification_count > 0, |this| {
                    this.child(
                        div()
                            .absolute()
                            .top(px(1.))
                            .right(px(1.))
                            .min_w(px(15.))
                            .h(px(15.))
                            .px(px(3.))
                            .rounded(px(8.))
                            .bg(p.danger)
                            .text_color(gpui::white())
                            .text_size(ui_px(10.))
                            .font_weight(FontWeight::BOLD)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(if notification_count > 9 {
                                "9+".to_owned()
                            } else {
                                notification_count.to_string()
                            }),
                    )
                }),
        );

        // 命令面板
        column = column.child(
            div()
                .id("act-command")
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(p.fg_muted)
                .hover(move |style| style.bg(p.hover).text_color(p.fg))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.notifications_open = false;
                    this.open_overlay(OverlayMode::Command, window, cx)
                }))
                .tooltip(|window, cx| Tooltip::new("命令面板").build(window, cx))
                .child(Icon::new(IconName::Command).with_size(px(21.))),
        );
        // 菜单与设置
        let menu_open = self.menu_open;
        column = column.child(
            div()
                .id("act-settings")
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(if menu_open { p.accent_text } else { p.fg_muted })
                .when(menu_open, |this| this.bg(p.tint))
                .hover(move |style| {
                    if menu_open {
                        style
                    } else {
                        style.bg(p.hover).text_color(p.fg)
                    }
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    this.notifications_open = false;
                    this.menu_open = !this.menu_open;
                    if !this.menu_open {
                        this.menu_sub = None;
                    }
                    this.sync_preview_visibility(cx);
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                }))
                .tooltip(|window, cx| Tooltip::new("菜单与设置").build(window, cx))
                .child(Icon::new(IconName::Settings).with_size(px(21.))),
        );

        column
    }

    pub(super) fn render_context_menu(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(menu) = self.context_menu.clone() else {
            return div().into_any_element();
        };
        let mut items: Vec<gpui::AnyElement> = Vec::new();
        match &menu.kind {
            ContextMenuKind::Tree { .. } | ContextMenuKind::TreeRoot => {
                // 空白处菜单作用于工作区根目录：不提供剪切/复制/折叠/重命名/删除，改为新建
                let root_menu = matches!(&menu.kind, ContextMenuKind::TreeRoot);
                let (path, is_dir): (PathBuf, bool) = match &menu.kind {
                    ContextMenuKind::TreeRoot => (
                        self.workspace.root().unwrap_or(Path::new("")).to_path_buf(),
                        true,
                    ),
                    ContextMenuKind::Tree { path, is_dir } => (path.clone(), *is_dir),
                    _ => unreachable!(),
                };
                let relative = if root_menu {
                    ".".to_owned()
                } else {
                    path.strip_prefix(self.workspace.root().unwrap_or(&path))
                        .map(|p| p.to_string_lossy().replace('\\', "/"))
                        .unwrap_or_default()
                };
                // 新建类操作排在最前：空白处与文件夹行都在该目录下创建
                if is_dir {
                    items.push(self.context_menu_item(
                        "ctx-root-new-file",
                        "新建文件",
                        p,
                        cx.listener(|this, _, window, cx| {
                            this.context_menu = None;
                            this.prompt_new_file(window, cx);
                        }),
                    ));
                    items.push(self.context_menu_item(
                        "ctx-root-new-folder",
                        "新建文件夹",
                        p,
                        cx.listener(|this, _, window, cx| {
                            this.context_menu = None;
                            this.prompt_new_folder(window, cx);
                        }),
                    ));
                }
                if is_dir {
                    items.push(div().h(px(1.)).bg(p.border).my(px(2.)).into_any_element());
                }
                // 文件在资源管理器中定位；文件夹直接打开
                let reveal_path = path.to_path_buf();
                items.push(self.context_menu_item(
                    "ctx-reveal",
                    "在文件资源管理器中打开",
                    p,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        cx.notify();
                        if is_dir {
                            cx.open_with_system(&reveal_path);
                        } else {
                            cx.reveal_path(&reveal_path);
                        }
                    }),
                ));
                items.push(div().h(px(1.)).bg(p.border).my(px(2.)).into_any_element());
                if !root_menu {
                    let cut_path = path.to_path_buf();
                    items.push(self.context_menu_item(
                        "ctx-cut",
                        "剪切",
                        p,
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            if let Err(err) =
                                crate::clipboard_files::write(std::slice::from_ref(&cut_path), true)
                            {
                                this.show_toast(format!("剪切失败：{err}"));
                            }
                            cx.notify();
                        }),
                    ));
                    let copy_path = path.to_path_buf();
                    items.push(self.context_menu_item(
                        "ctx-copy",
                        "复制",
                        p,
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            if let Err(err) = crate::clipboard_files::write(
                                std::slice::from_ref(&copy_path),
                                false,
                            ) {
                                this.show_toast(format!("复制失败：{err}"));
                            }
                            cx.notify();
                        }),
                    ));
                }
                if is_dir {
                    // 只有剪贴板里确有文件列表时「粘贴」才可用
                    let can_paste = crate::clipboard_files::read().is_some();
                    let paste_path = path.to_path_buf();
                    items.push(if can_paste {
                        self.context_menu_item(
                            "ctx-paste",
                            "粘贴",
                            p,
                            cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.paste_into(&paste_path);
                                cx.notify();
                            }),
                        )
                    } else {
                        self.context_menu_item_disabled("ctx-paste", "粘贴", p)
                    });
                }
                items.push(div().h(px(1.)).bg(p.border).my(px(2.)).into_any_element());
                let absolute_path = path.to_string_lossy().to_string();
                items.push(self.context_menu_item(
                    "ctx-copy-path",
                    "复制路径",
                    p,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                            absolute_path.clone(),
                        ));
                        cx.notify();
                    }),
                ));
                let relative_path = relative.clone();
                items.push(self.context_menu_item(
                    "ctx-copy-relative-path",
                    "复制相对路径",
                    p,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                            relative_path.clone(),
                        ));
                        cx.notify();
                    }),
                ));
                if !is_dir && let Some(kind) = openstark_preview::markdown::preview_kind(&path) {
                    let preview_path = path.clone();
                    items.push(self.context_menu_item(
                        "ctx-open-preview",
                        "打开预览",
                        p,
                        cx.listener(move |this, _, window, cx| {
                            this.context_menu = None;
                            this.open_preview_for_path(
                                preview_path.to_path_buf(),
                                kind,
                                window,
                                cx,
                            );
                        }),
                    ));
                }
                if is_dir {
                    let collapse_path = path.to_path_buf();
                    if !root_menu {
                        items.push(self.context_menu_item(
                            "ctx-collapse-folder",
                            "折叠此文件夹",
                            p,
                            cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.workspace.collapse_dir(&collapse_path);
                                cx.notify();
                            }),
                        ));
                    }
                }
                if !root_menu {
                    items.push(div().h(px(1.)).bg(p.border).my(px(2.)).into_any_element());
                    let rename_path = path.to_path_buf();
                    items.push(self.context_menu_item(
                        "ctx-rename",
                        "重命名",
                        p,
                        cx.listener(move |this, _, window, cx| {
                            this.context_menu = None;
                            this.prompt_rename(rename_path.clone(), window, cx);
                        }),
                    ));
                    let delete_path = path.to_path_buf();
                    items.push(self.context_menu_item(
                        "ctx-delete",
                        "删除",
                        p,
                        cx.listener(move |this, _, window, cx| {
                            this.context_menu = None;
                            this.prompt_delete(delete_path.clone(), window, cx);
                        }),
                    ));
                }
            }
            ContextMenuKind::GitChange { file } => {
                let file = file.clone();
                let relative_path = file.replace('\\', "/");
                let root = self
                    .git
                    .repo_root
                    .clone()
                    .or_else(|| self.git.root.clone())
                    .or_else(|| self.workspace.root().map(Path::to_path_buf));
                let absolute = root
                    .as_ref()
                    .map(|r| r.join(&relative_path))
                    .unwrap_or_else(|| PathBuf::from(&relative_path));
                let is_staged = self
                    .git
                    .changes
                    .iter()
                    .find(|c| c.path.to_string_lossy().replace('\\', "/") == relative_path)
                    .is_some_and(|c| c.staged());
                let is_untracked = self
                    .git
                    .changes
                    .iter()
                    .find(|c| c.path.to_string_lossy().replace('\\', "/") == relative_path)
                    .is_some_and(|c| c.is_untracked());

                let open_target = absolute.clone();
                let open_remote = self.remote.session.is_some();
                let open_relative = relative_path.clone();
                items.push(self.context_menu_item(
                    "ctx-git-open",
                    "打开文件",
                    p,
                    cx.listener(move |this, _, window, cx| {
                        this.context_menu = None;
                        if open_remote {
                            this.open_remote_file(open_relative.clone(), cx);
                        } else {
                            this.open_file(open_target.clone(), window, cx);
                        }
                    }),
                ));
                let reveal_target = absolute.clone();
                items.push(self.context_menu_item(
                    "ctx-git-reveal",
                    "在文件资源管理器中显示",
                    p,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        cx.reveal_path(&reveal_target);
                    }),
                ));
                let diff_relative = relative_path.clone();
                items.push(self.context_menu_item(
                    "ctx-git-diff",
                    if is_staged {
                        "查看暂存区差异"
                    } else {
                        "查看工作树差异"
                    },
                    p,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.select_git_file(diff_relative.clone(), cx);
                        if !matches!(
                            this.tabs.get(this.active_tab).map(|tab| &tab.content),
                            Some(TabContent::GitCommit)
                        ) {
                            this.open_git_commit(cx);
                        }
                        cx.notify();
                    }),
                ));
                items.push(div().h(px(1.)).bg(p.border).my(px(2.)).into_any_element());
                let stage_target = relative_path.clone();
                items.push(self.context_menu_item(
                    "ctx-git-stage",
                    if is_staged {
                        "取消暂存"
                    } else {
                        "暂存文件"
                    },
                    p,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.git_toggle_stage(stage_target.clone(), cx);
                    }),
                ));
                if !is_staged {
                    let all_target = relative_path.clone();
                    items.push(self.context_menu_item(
                        "ctx-git-stage-all",
                        "暂存全部更改",
                        p,
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            let _ = all_target;
                            this.git_stage_all_action(cx);
                        }),
                    ));
                }
                if !is_untracked {
                    let discard_target = relative_path.clone();
                    items.push(self.context_menu_item(
                        "ctx-git-discard",
                        "丢弃更改",
                        p,
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            this.confirm = Some(ConfirmRequest {
                                title: "丢弃更改",
                                message: format!(
                                    "将丢弃 {discard_target} 的工作区修改，此操作不可撤销。"
                                ),
                                action: ConfirmAction::RollbackFile(discard_target.clone()),
                                alternate: None,
                                choose: false,
                            });
                            cx.notify();
                        }),
                    ));
                }
                items.push(div().h(px(1.)).bg(p.border).my(px(2.)).into_any_element());
                let copy_abs = absolute.to_string_lossy().to_string();
                items.push(self.context_menu_item(
                    "ctx-git-copy-path",
                    "复制路径",
                    p,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_abs.clone()));
                        cx.notify();
                    }),
                ));
                let copy_rel = relative_path.clone();
                items.push(self.context_menu_item(
                    "ctx-git-copy-relative",
                    "复制相对路径",
                    p,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_rel.clone()));
                        cx.notify();
                    }),
                ));
            }
            ContextMenuKind::DbConnection { connection_id } => {
                let conn_id = connection_id.clone();
                let conn_id_open = connection_id.clone();
                let conn_id_edit = connection_id.clone();
                let conn_id_dup = connection_id.clone();
                let conn_id_del = connection_id.clone();
                if let Some(conn) = self.db.config.connection(connection_id).cloned() {
                    items.push(self.context_menu_item(
                        "ctx-db-connect",
                        "连接",
                        p,
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            this.open_db_tab(&conn_id_open, cx);
                        }),
                    ));
                    items.push(self.context_menu_item(
                        "ctx-db-edit",
                        "编辑连接…",
                        p,
                        cx.listener(move |this, _, window, cx| {
                            this.context_menu = None;
                            this.open_db_conn_dialog(Some(&conn_id_edit), None, window, cx);
                        }),
                    ));
                    items.push(self.context_menu_item(
                        "ctx-db-duplicate",
                        "复制连接",
                        p,
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            this.db_duplicate_connection(&conn_id_dup, cx);
                        }),
                    ));
                    // 移至分组：每个分组一项（平铺，分组名带层级路径）
                    let groups = self.db.config.groups.clone();
                    items.push(div().h(px(1.)).bg(p.border).my(px(2.)).into_any_element());
                    let ungrouped_id = String::new();
                    let connection_for_ungroup = conn_id.clone();
                    items.push(self.context_menu_item(
                        "ctx-db-move-none",
                        "未分组",
                        p,
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            this.db_move_connection(&connection_for_ungroup, &ungrouped_id, cx);
                        }),
                    ));
                    for (index, group) in groups.iter().enumerate() {
                        let gid = group.id.clone();
                        let path = self.db.config.group_path(&gid);
                        let cid = conn_id.clone();
                        let id: &'static str =
                            Box::leak(format!("ctx-db-move-{index}").into_boxed_str());
                        let label: &'static str = Box::leak(path.into_boxed_str());
                        items.push(self.context_menu_item(
                            id,
                            label,
                            p,
                            cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.db_move_connection(&cid, &gid, cx);
                            }),
                        ));
                    }
                    items.push(div().h(px(1.)).bg(p.border).my(px(2.)).into_any_element());
                    items.push(self.context_menu_item(
                        "ctx-db-delete",
                        "删除连接",
                        p,
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            this.confirm_db_delete_connection(conn_id_del.clone(), cx);
                        }),
                    ));
                    let _ = conn;
                }
            }
            ContextMenuKind::DbGroup { group_id } => {
                let gid_new = group_id.clone();
                let gid_child = group_id.clone();
                let gid_rename = group_id.clone();
                let gid_delete = group_id.clone();
                items.push(self.context_menu_item(
                    "ctx-db-group-new",
                    "新建连接…",
                    p,
                    cx.listener(move |this, _, window, cx| {
                        this.context_menu = None;
                        this.open_db_conn_dialog(None, Some(&gid_new), window, cx);
                    }),
                ));
                items.push(self.context_menu_item(
                    "ctx-db-group-child",
                    "新建子分组…",
                    p,
                    cx.listener(move |this, _, window, cx| {
                        this.context_menu = None;
                        this.prompt_db_new_group(gid_child.clone(), window, cx);
                    }),
                ));
                items.push(div().h(px(1.)).bg(p.border).my(px(2.)).into_any_element());
                items.push(self.context_menu_item(
                    "ctx-db-group-rename",
                    "重命名分组…",
                    p,
                    cx.listener(move |this, _, window, cx| {
                        this.context_menu = None;
                        this.prompt_db_rename_group(gid_rename.clone(), window, cx);
                    }),
                ));
                items.push(self.context_menu_item(
                    "ctx-db-group-delete",
                    "删除分组",
                    p,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.confirm_db_delete_group(gid_delete.clone(), cx);
                    }),
                ));
            }
            ContextMenuKind::Tab { index } => {
                let target = *index;
                let can_close = self.tabs.get(target).is_some();
                items.push(self.context_menu_item(
                    "ctx-tab-close",
                    "关闭",
                    p,
                    cx.listener(move |this, _, window, cx| {
                        this.context_menu = None;
                        this.close_tab(target, window, cx);
                    }),
                ));
                items.push(self.context_menu_item(
                    "ctx-tab-close-others",
                    "关闭其他",
                    p,
                    cx.listener(move |this, _, window, cx| {
                        this.context_menu = None;
                        this.close_other_tabs(target, window, cx);
                    }),
                ));
                items.push(self.context_menu_item(
                    "ctx-tab-close-right",
                    "关闭右侧",
                    p,
                    cx.listener(move |this, _, window, cx| {
                        this.context_menu = None;
                        this.close_tabs_right(target, window, cx);
                    }),
                ));
                items.push(self.context_menu_item(
                    "ctx-tab-close-all",
                    "全部关闭",
                    p,
                    cx.listener(move |this, _, window, cx| {
                        this.context_menu = None;
                        this.close_all_tabs(window, cx);
                    }),
                ));
                if can_close {
                    let pin_index = target;
                    items.push(div().h(px(1.)).bg(p.border).my(px(2.)).into_any_element());
                    items.push(self.context_menu_item(
                        "ctx-tab-pin",
                        "固定标签页",
                        p,
                        cx.listener(move |this, _, _, cx| {
                            if let Some(tab) = this.tabs.get_mut(pin_index) {
                                tab.transient = false;
                            }
                            this.context_menu = None;
                            cx.notify();
                        }),
                    ));
                }
            }
        }
        // 菜单底部超出窗口时改为在光标上方展开（高度按条目数估算）
        let estimated_height = 12. + items.len() as f32 * 25.;
        let top = if self.viewport_height > 0. && menu.y + estimated_height > self.viewport_height {
            (menu.y - 16. - estimated_height).max(4.)
        } else {
            menu.y
        };
        div()
            .id("context-menu")
            .absolute()
            .left(px(menu.x))
            .top(px(top))
            .w(px(190.))
            .p(px(5.))
            .rounded(px(7.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border_strong)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(1.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(items)
            .into_any_element()
    }

    pub(super) fn context_menu_item(
        &self,
        id: &'static str,
        label: &'static str,
        p: Palette,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> gpui::AnyElement {
        div()
            .id(id)
            .px(px(8.))
            .py(px(4.))
            .rounded(px(3.))
            .text_size(ui_px(13.))
            .text_color(p.fg)
            .cursor_pointer()
            .hover(move |style| style.bg(p.hover))
            .on_click(on_click)
            .child(label)
            .into_any_element()
    }

    /// 切换工作区确认框：说明目标工作区与影响，提供「取消 / 在新窗口打开 / 在此窗口打开」。
    pub(super) fn render_workspace_switch_dialog(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (name, detail, can_new_window) = match self.workspace_switch.as_ref() {
            Some(WorkspaceTarget::Local(root)) => (
                root.file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| root.to_string_lossy().to_string()),
                root.to_string_lossy().to_string(),
                true,
            ),
            Some(WorkspaceTarget::Remote(connection)) => {
                let kind = match connection.kind {
                    openstark_remote::RemoteKind::Ssh => "SSH",
                    openstark_remote::RemoteKind::Wsl => "WSL",
                };
                (
                    connection.name.clone(),
                    format!("{kind} · {}", connection.host),
                    false,
                )
            }
            None => return div().into_any_element(),
        };
        let current = self
            .remote
            .session
            .as_ref()
            .map(|session| session.connection.name.clone())
            .unwrap_or_else(|| self.workspace.name());
        let mut buttons = h_flex().gap(px(8.)).justify_end().child(
            div()
                .id("ws-switch-cancel")
                .px(px(12.))
                .py(px(5.))
                .rounded(px(5.))
                .bg(p.surface2)
                .text_size(ui_px(12.))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.cancel_workspace_switch(cx)))
                .child("取消"),
        );
        if can_new_window {
            buttons = buttons.child(
                div()
                    .id("ws-switch-new-window")
                    .px(px(12.))
                    .py(px(5.))
                    .rounded(px(5.))
                    .bg(p.surface2)
                    .text_size(ui_px(12.))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.open_workspace_in_new_window(cx)))
                    .child("在新窗口打开"),
            );
        }
        let buttons = buttons.child(
            div()
                .id("ws-switch-here")
                .px(px(12.))
                .py(px(5.))
                .rounded(px(5.))
                .bg(p.accent)
                .text_color(gpui::white())
                .text_size(ui_px(12.))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.open_workspace_here(cx)))
                .child("在此窗口打开"),
        );
        div()
            .id("ws-switch-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(120.))
            .bg(p.overlay)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.cancel_workspace_switch(cx)),
            )
            .child(
                div()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .w(px(460.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(12.))
                    .rounded(px(7.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("切换工作区"))
                    .child(
                        div()
                            .text_size(ui_px(12.))
                            .child(format!("要打开工作区「{name}」")),
                    )
                    .child(
                        div()
                            .text_size(ui_px(12.))
                            .text_color(p.fg_muted)
                            .child(detail),
                    )
                    .child(div().text_size(ui_px(12.)).child(format!(
                        "在此窗口打开会关闭当前工作区「{current}」的全部标签页{}。",
                        if can_new_window {
                            "；也可以在新窗口打开，保留当前窗口"
                        } else {
                            ""
                        }
                    )))
                    .child(buttons),
            )
            .into_any_element()
    }

    /// 不可用的菜单项：灰字、无悬停反馈、不响应点击。
    pub(super) fn context_menu_item_disabled(
        &self,
        id: &'static str,
        label: &'static str,
        p: Palette,
    ) -> gpui::AnyElement {
        div()
            .id(id)
            .px(px(8.))
            .py(px(4.))
            .rounded(px(3.))
            .text_size(ui_px(13.))
            .text_color(p.fg_muted)
            .child(label)
            .into_any_element()
    }

    /// 把剪贴板里的文件列表粘贴到 `dest`：复制逐项拷贝，剪切拷贝后删除源；
    /// 遇到同名目标或拷贝失败即停止并提示，剪切全部成功后清空剪贴板。
    pub(super) fn paste_into(&mut self, dest: &std::path::Path) {
        let Some(list) = crate::clipboard_files::read() else {
            self.show_toast("剪贴板中没有文件");
            return;
        };
        let mut failure = None;
        for source in &list.paths {
            let Some(name) = source.file_name() else {
                continue;
            };
            let target = dest.join(name);
            let nested = source.is_dir() && target.starts_with(source);
            if nested || target.exists() {
                failure = Some(format!("目标已存在: {}", name.to_string_lossy()));
                break;
            }
            let copied = if source.is_dir() {
                crate::knowledge::copy_dir_all(source, &target)
            } else {
                std::fs::copy(source, &target).map(|_| ())
            };
            let outcome = copied.and_then(|()| {
                if list.cut {
                    if source.is_dir() {
                        std::fs::remove_dir_all(source)
                    } else {
                        std::fs::remove_file(source)
                    }
                } else {
                    Ok(())
                }
            });
            if let Err(err) = outcome {
                failure = Some(format!("{}: {err}", name.to_string_lossy()));
                break;
            }
        }
        self.workspace.refresh_file_index();
        match failure {
            Some(reason) => self.show_toast(format!("粘贴失败：{reason}")),
            None if list.cut => crate::clipboard_files::clear(),
            None => {}
        }
    }

    pub(super) fn render_menu_popover(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // 一级菜单：分组入口；每组展开二级菜单，功能增多时不会挤在一层
        let groups: Vec<(&'static str, Vec<(&'static str, CommandAction)>)> = vec![
            (
                "文件",
                vec![
                    ("打开文件夹…", CommandAction::OpenFolder),
                    ("保存", CommandAction::Save),
                    ("最近工作区", CommandAction::OpenRecent),
                ],
            ),
            (
                "编辑",
                vec![
                    ("在文件中查找…", CommandAction::SearchPanel),
                    ("切换侧栏", CommandAction::ToggleSidebar),
                ],
            ),
            (
                "查看",
                vec![
                    ("专注模式", CommandAction::ToggleFocusMode),
                    ("切换主题", CommandAction::ToggleTheme),
                    ("切换分屏", CommandAction::ToggleSplit),
                    ("切换行 Blame", CommandAction::ToggleBlame),
                    ("大纲", CommandAction::OpenOutline),
                ],
            ),
            (
                "转到",
                vec![
                    ("知识库", CommandAction::OpenKnowledge),
                    ("远程资源管理器", CommandAction::OpenRemote),
                ],
            ),
            (
                "运行",
                vec![
                    ("任务", CommandAction::OpenTasks),
                    ("新建终端", CommandAction::NewTerminal),
                    ("Git 查看变更", CommandAction::GitCommit),
                ],
            ),
        ];
        let singles: Vec<(&'static str, CommandAction)> = vec![
            ("检查更新", CommandAction::CheckUpgrade),
            ("设置", CommandAction::OpenSettings),
            ("关于 OpenStark", CommandAction::About),
        ];
        let mut panel = div()
            .id("main-menu")
            .absolute()
            .left(px(ACTIVITY_WIDTH + 4.))
            .bottom(px(32.))
            .w(px(206.))
            .p(px(5.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border_strong)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(1.));
        for (label, _actions) in groups {
            let open = self.menu_sub == Some(label);
            panel = panel.child(
                div()
                    .id(SharedString::from(format!("menu-{label}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(30.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .text_size(ui_px(13.))
                    .text_color(p.fg2)
                    .cursor_pointer()
                    .when(open, |this| {
                        this.bg(p.surface3)
                            .text_color(p.accent_text)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered && this.menu_sub != Some(label) {
                            this.menu_sub = Some(label);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.menu_sub = Some(label);
                        cx.notify();
                    }))
                    .child(label)
                    .child(Icon::new(IconName::ChevronRight).with_size(px(12.))),
            );
        }
        panel = panel.child(div().h(px(1.)).bg(p.border).my(px(2.)).into_any_element());
        for (label, action) in singles {
            panel = panel.child(
                div()
                    .id(SharedString::from(format!("menu-{label}")))
                    .flex()
                    .items_center()
                    .h(px(30.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .text_size(ui_px(13.))
                    .text_color(p.fg2)
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if *hovered && this.menu_sub.is_some() {
                            this.menu_sub = None;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.menu_open = false;
                        this.menu_sub = None;
                        this.run_command(action, cx);
                    }))
                    .child(label),
            );
        }
        panel.occlude()
    }

    /// 主菜单二级面板：按分组列出具体命令。
    pub(super) fn render_menu_sub(
        &self,
        p: Palette,
        group: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // 二级菜单紧贴被展开分组：按该分组在一级菜单中的行位置向下偏移
        const ROW_HEIGHT: f32 = 30.;
        const TOP_ROWS: usize = 3; // 单项区域在底部的行数（检查更新/设置/关于）
        let group_index = ["文件", "编辑", "查看", "转到", "运行"]
            .iter()
            .position(|label| *label == group)
            .unwrap_or(0);
        // 一级菜单自下而上：单项区（检查更新/设置/关于）→ 分隔线 → 运行…文件。
        // 二级菜单底边与所展开分组底边对齐，因此偏移 = 单项区高度 + 该分组下面的分组行数。
        let singles_height = TOP_ROWS as f32 * ROW_HEIGHT + 5.;
        let rows_below = (4 - group_index) as f32 * ROW_HEIGHT;
        let sub_offset = singles_height + rows_below;
        let items: &[(&str, CommandAction)] = match group {
            "文件" => &[
                ("打开文件夹…", CommandAction::OpenFolder),
                ("保存", CommandAction::Save),
                ("最近工作区", CommandAction::OpenRecent),
            ],
            "编辑" => &[
                ("在文件中查找…", CommandAction::SearchPanel),
                ("切换侧栏", CommandAction::ToggleSidebar),
            ],
            "查看" => &[
                ("专注模式", CommandAction::ToggleFocusMode),
                ("切换主题", CommandAction::ToggleTheme),
                ("切换分屏", CommandAction::ToggleSplit),
                ("切换行 Blame", CommandAction::ToggleBlame),
                ("大纲", CommandAction::OpenOutline),
            ],
            "转到" => &[
                ("知识库", CommandAction::OpenKnowledge),
                ("远程资源管理器", CommandAction::OpenRemote),
            ],
            "运行" => &[
                ("任务", CommandAction::OpenTasks),
                ("新建终端", CommandAction::NewTerminal),
                ("Git 查看变更", CommandAction::GitCommit),
            ],
            _ => &[],
        };
        let mut panel = div()
            .id("menu-sub")
            .absolute()
            .left(px(ACTIVITY_WIDTH + 4. + 220. + 6.))
            .bottom(px(40. + sub_offset))
            .w(px(244.))
            .max_h(px(460.))
            .p(px(5.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border_strong)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(1.))
            .occlude()
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(ui_px(12.))
                    .text_color(p.fg_muted)
                    .child(group),
            );
        for (label, action) in items.iter().copied() {
            panel = panel.child(
                div()
                    .id(SharedString::from(format!("menu-sub-{label}")))
                    .flex()
                    .items_center()
                    .h(px(26.))
                    .px(px(8.))
                    .rounded(px(3.))
                    .text_size(ui_px(12.))
                    .text_color(p.fg2)
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.menu_open = false;
                        this.menu_sub = None;
                        this.run_command(action, cx);
                    }))
                    .child(label),
            );
        }
        panel
    }

    pub(super) fn render_sidebar(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut header = h_flex()
            .id("sidebar-drag-header")
            .h(px(40.))
            .pl(px(10.))
            .pr(px(6.))
            .pt(px(4.))
            .justify_between()
            .border_b_1()
            .border_color(p.border)
            .text_color(p.fg)
            .text_size(ui_px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .window_control_area(WindowControlArea::Drag)
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .child(self.panel.title()),
            );
        match self.panel {
            Panel::Files => {
                // 原型 v2 资源管理器头部动作：定位当前文件 / 全部折叠 / 刷新（26×26 图标按钮，间距 2px）。
                let actions = h_flex()
                    .gap(px(2.))
                    .flex_shrink_0()
                    .items_center()
                    .child(tool_button_with_tip(
                        "files-reveal",
                        IconName::Crosshair,
                        "定位当前文件",
                        p,
                        cx.listener(|this, _, _, cx| this.reveal_active_file(cx)),
                    ))
                    .child(tool_button_with_tip(
                        "files-collapse",
                        IconName::ListCollapse,
                        "全部折叠",
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.workspace.collapse_all();
                            this.explorer_selected = None;
                            cx.notify();
                        }),
                    ))
                    .child(tool_button_with_tip(
                        "files-refresh",
                        IconName::RefreshCw,
                        "刷新",
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.workspace.refresh_file_index();
                            this.refresh_git(cx);
                            cx.notify();
                        }),
                    ));
                header = header.child(actions);
            }
            Panel::Knowledge => {
                header = header.child(tool_button(
                    "kb-new-note-header",
                    IconName::Plus,
                    p,
                    cx.listener(|this, _, window, cx| this.prompt_knowledge_new_note(window, cx)),
                ));
            }
            Panel::Database => {
                header = header
                    .child(tool_button(
                        "db-new-connection",
                        IconName::Plus,
                        p,
                        cx.listener(|this, _, window, cx| {
                            this.open_db_conn_dialog(None, None, window, cx)
                        }),
                    ))
                    .child(tool_button(
                        "db-new-group",
                        IconName::FolderPlus,
                        p,
                        cx.listener(|this, _, window, cx| {
                            this.prompt_db_new_group(String::new(), window, cx)
                        }),
                    ))
                    .child(tool_button(
                        "db-refresh",
                        IconName::RefreshCw,
                        p,
                        cx.listener(|this, _, _, cx| {
                            let data_dir = this.data_dir.clone();
                            this.db.config = openstark_db::DbConfig::load(
                                data_dir.as_deref().unwrap_or(std::path::Path::new("data")),
                            );
                            this.db.states.clear();
                            cx.notify();
                        }),
                    ));
            }
            Panel::Remote => {
                header = header.child(tool_button(
                    "remote-new-connection",
                    IconName::Plus,
                    p,
                    cx.listener(|this, _, window, cx| this.open_connect_form(None, window, cx)),
                ));
            }
            _ => {}
        }

        let body = match self.panel {
            Panel::Files => self.render_files_panel(p, cx).into_any_element(),
            Panel::Search => self.render_search_panel(p, cx).into_any_element(),
            Panel::Git => self.render_git_panel(p, cx).into_any_element(),
            Panel::Knowledge => self.render_knowledge_panel(p, cx).into_any_element(),
            Panel::Database => self.render_db_panel(p, cx).into_any_element(),
            Panel::Remote => self.render_remote_panel(p, cx).into_any_element(),
            Panel::Outline => self.render_outline_panel(p, cx).into_any_element(),
            Panel::Tasks => self.render_tasks_panel(p, cx).into_any_element(),
            Panel::Problems => self.render_problems_panel(p, cx).into_any_element(),
        };

        div()
            .id("sidebar")
            .flex()
            .flex_col()
            .w(px(self.sidebar_width))
            .h_full()
            .flex_shrink_0()
            .bg(p.surface)
            .border_r_1()
            .border_color(p.border)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.side_hovered != *hovered {
                    this.side_hovered = *hovered;
                    cx.notify();
                }
            }))
            .on_drag_move::<SidebarDrag>(cx.listener(
                |this, event: &gpui::DragMoveEvent<SidebarDrag>, _, cx| {
                    if let Some((origin_x, origin_width)) = this.sidebar_drag_origin {
                        let next = (origin_width + f32::from(event.event.position.x) - origin_x)
                            .clamp(180., 460.);
                        if (next - this.sidebar_width).abs() > 0.5 {
                            this.sidebar_width = next;
                            cx.notify();
                        }
                    }
                },
            ))
            .child(header)
            .child(body)
    }

    /// 侧栏右侧拖动分隔条：拖动时实时调整宽度并持久化。
    pub(super) fn render_sidebar_resizer(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("sidebar-resizer")
            .absolute()
            .top(px(0.))
            .bottom(px(0.))
            .left(px(ACTIVITY_WIDTH + self.sidebar_width - 3.))
            .w(px(6.))
            .cursor_col_resize()
            .occlude()
            .hover(move |style| style.bg(p.accent.opacity(0.35)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.sidebar_drag_origin =
                        Some((f32::from(event.position.x), this.sidebar_width));
                    cx.notify();
                }),
            )
            .on_drag(SidebarDrag, |_, _, _, cx| cx.new(|_| SidebarDragPreview))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.sidebar_drag_origin.take().is_some() {
                        this.settings.appearance.sidebar_width = this.sidebar_width;
                        this.persist_settings();
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.sidebar_drag_origin.take().is_some() {
                        this.settings.appearance.sidebar_width = this.sidebar_width;
                        this.persist_settings();
                        cx.notify();
                    }
                }),
            )
    }

    pub(super) fn render_files_panel(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if self.remote.session.is_some() {
            return self.render_remote_files_panel(p, cx).into_any_element();
        }
        let root_name = self.workspace.name();
        let version = self.workspace.version();
        let rows = self.workspace.tree_rows();
        let indent = self.settings.appearance.explorer_indent.clamp(8.0, 28.0);
        let row_height = self
            .settings
            .appearance
            .explorer_row_height
            .clamp(20.0, 36.0);
        let side_hovered = self.side_hovered;
        let selected_path = self.explorer_selected.clone();
        // 待定位行：渲染后滚动到该行
        let reveal_index = self
            .reveal_target
            .as_ref()
            .and_then(|target| rows.iter().position(|row| row.path == *target));
        if reveal_index.is_some() {
            self.reveal_target = None;
        }

        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .pt(px(4.))
            .pb(px(14.))
            .overflow_hidden();

        // 工作区根行（原型 v2：高度 24、半粗 13px；箭头槽 + 统一文件夹图标 + 名称 + 弱化路径；
        // 定位 / 折叠 / 刷新按钮位于侧栏头部，见 render_sidebar）。
        let root_path_label = self
            .workspace
            .root()
            .map(|root| root.to_string_lossy().into_owned())
            .unwrap_or_default();
        let root_row = h_flex()
            .pl(px(2.))
            .pr(px(3.))
            .h(px(24.))
            .gap(px(3.))
            .items_center()
            .text_color(p.fg)
            .text_size(ui_px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .w(px(16.))
                    .h(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(
                        Icon::new(IconName::ChevronDown)
                            .with_size(px(11.))
                            .text_color(p.fg_muted),
                    ),
            )
            .child(folder_icon(FolderKind::Normal, p))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .min_w(px(0.))
                    .flex_1()
                    .child(div().flex_shrink_0().whitespace_nowrap().child(root_name))
                    .child(
                        div()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(ui_px(11.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(p.fg_muted)
                            .child(root_path_label),
                    ),
            );
        body = body.child(root_row);

        let mut list = div()
            .id(("file-tree", version))
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .scrollbar_width(px(0.))
            .track_scroll(&self.explorer_scroll)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.notifications_open {
                        this.notifications_open = false;
                        this.sync_preview_visibility(cx);
                        cx.notify();
                    }
                    if this.context_menu.is_some() {
                        this.context_menu = None;
                        cx.notify();
                    }
                    if this.git.diff_menu_open {
                        this.git.diff_menu_open = false;
                        cx.notify();
                    }
                    if this.tab_overflow_open {
                        this.tab_overflow_open = false;
                        cx.notify();
                    }
                    if this.font_dropdown.is_some() {
                        this.font_dropdown = None;
                        cx.notify();
                    }
                    if this.menu_open {
                        this.menu_open = false;
                        this.menu_sub = None;
                        this.sync_preview_visibility(cx);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if this.workspace.root().is_none() {
                        return;
                    }
                    this.explorer_selected = None;
                    this.context_menu = Some(ContextMenu {
                        kind: ContextMenuKind::TreeRoot,
                        x: f32::from(event.position.x) + 2.,
                        y: f32::from(event.position.y) + 16.,
                    });
                    cx.notify();
                    cx.stop_propagation();
                }),
            )
            .on_drag_move::<SidebarDrag>(cx.listener(
                |this, event: &gpui::DragMoveEvent<SidebarDrag>, _, cx| {
                    if let Some((origin_x, origin_width)) = this.sidebar_drag_origin {
                        let next = (origin_width + f32::from(event.event.position.x) - origin_x)
                            .clamp(180., 460.);
                        if (next - this.sidebar_width).abs() > 0.5 {
                            this.sidebar_width = next;
                            cx.notify();
                        }
                    }
                },
            ));
        if rows.is_empty() {
            list = list.child(
                div()
                    .px(px(16.))
                    .py(px(8.))
                    .text_color(p.fg_muted)
                    .child("尚未打开文件夹"),
            );
        }
        // 快照 Git 状态表，用于文件树按 IDEA 风格着色
        let git_statuses: Vec<(String, char)> = self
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
            let is_dir = row.is_dir;
            let expanded = row.expanded;
            let depth = row.depth;
            let path = row.path.clone();
            let relative = row.relative.clone();
            let status_letter = if is_dir {
                None
            } else {
                git_statuses
                    .iter()
                    .find(|(file, _)| *file == relative)
                    .map(|(_, letter)| *letter)
            };
            let name_color = status_letter.map(|letter| git_status_color(letter, p));
            if Some(index) == reveal_index {
                self.explorer_scroll.scroll_to_item(index);
            }
            let selected = selected_path.as_deref() == Some(path.as_path());
            let full_name = row.name.clone();
            let show_tooltip = self.context_menu.is_none();
            let mut row_el = h_flex()
                .id(("tree-row", index))
                .pl(px(2. + depth as f32 * indent))
                .pr(px(3.))
                .h(px(row_height))
                .min_h(px(row_height))
                .max_h(px(row_height))
                .flex_shrink_0()
                .gap(px(3.))
                .items_center()
                .cursor_pointer()
                .text_color(p.fg)
                .when(selected, |this| this.bg(p.row_selected))
                .hover(move |style| style.bg(p.hover))
                .when(show_tooltip, |this| {
                    this.tooltip(move |window, cx| {
                        Tooltip::new(full_name.clone()).build(window, cx)
                    })
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener({
                        let path = path.clone();
                        move |this, event: &MouseDownEvent, window, cx| {
                            if this.notifications_open {
                                this.notifications_open = false;
                                this.sync_preview_visibility(cx);
                            }
                            this.context_menu = None;
                            this.explorer_selected = Some(path.clone());
                            if is_dir {
                                // 单击文件夹：展开/收起（VS Code 行为）
                                this.workspace.toggle_dir(&path);
                            } else if event.click_count >= 2 {
                                // 双击文件：固定为正式标签
                                this.open_file_with(path.clone(), false, window, cx);
                            } else {
                                // 单击文件：临时预览标签
                                this.open_file_with(path.clone(), true, window, cx);
                            }
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener({
                        let path = path.clone();
                        move |this, event: &MouseDownEvent, _, cx| {
                            this.explorer_selected = Some(path.clone());
                            this.context_menu = Some(ContextMenu {
                                kind: ContextMenuKind::Tree {
                                    path: path.clone(),
                                    is_dir,
                                },
                                x: f32::from(event.position.x) + 2.,
                                y: f32::from(event.position.y) + 16.,
                            });
                            cx.notify();
                            // 行菜单不再冒泡到列表，避免被空白处菜单覆盖
                            cx.stop_propagation();
                        }
                    }),
                );
            // 固定列槽：箭头 16px → 图标 16px → 名称；叶节点保留空箭头槽保证同父级列对齐。
            let arrow_slot = div()
                .w(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0();
            if is_dir {
                let kind = folder_kind(&relative, &row.name);
                row_el = row_el
                    .child(
                        arrow_slot.child(
                            Icon::new(if expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .with_size(px(12.))
                            .text_color(p.fg_muted),
                        ),
                    )
                    .child(folder_icon(kind, p));
            } else {
                row_el = row_el.child(arrow_slot).child(file_type_icon(&row.name));
            }
            // 选中行文字保持 --fg，优先级高于 Git 状态色。
            row_el = row_el.child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(p.fg)
                    .when(!selected, |this| {
                        this.when_some(name_color, |this, color| this.text_color(color))
                    })
                    .child(row.name.clone()),
            );
            if let Some(letter) = status_letter {
                row_el = row_el.child(
                    div()
                        .text_size(ui_px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if selected {
                            p.fg
                        } else {
                            git_status_color(letter, p)
                        })
                        .child(letter.to_string()),
                );
            }
            list = list.child(row_el);
        }
        body.child(
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .child(list)
                .child(
                    div()
                        .absolute()
                        .top(px(0.))
                        .right(px(0.))
                        .bottom(px(0.))
                        .w(px(8.))
                        .child(
                            gpui_component::scroll::Scrollbar::vertical(&self.explorer_scroll)
                                .mode(gpui_component::scroll::ScrollbarMode::Always)
                                .viewport_from_layout()
                                .styles(move |styles| {
                                    let thumb_alpha = if side_hovered { 0.45 } else { 0.0 };
                                    styles
                                        .track(|track| {
                                            track.width(px(8.)).bg(gpui::transparent_black())
                                        })
                                        .thumb(move |thumb| {
                                            thumb
                                                .width(px(4.))
                                                .radius(px(2.))
                                                .inset(px(2.))
                                                .min_length(px(28.))
                                                .bg(p.fg_muted.opacity(thumb_alpha))
                                        })
                                        .thumb_hover(|thumb| {
                                            thumb
                                                .width(px(6.))
                                                .radius(px(3.))
                                                .inset(px(1.))
                                                .bg(p.fg2)
                                        })
                                }),
                        ),
                ),
        )
        .into_any_element()
    }

    /// 当前编辑文件的概览：大小 · 行数 · 字数（非文本标签返回空）。
    /// 定位当前打开文件：展开其父目录链并选中、滚动到对应行。
    pub(super) fn reveal_active_file(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self
            .tabs
            .get(self.active_tab)
            .and_then(|tab| tab.path.clone())
        else {
            self.show_toast("当前没有可定位的文件");
            return;
        };
        if let Some(root) = self.workspace.root().map(|root| root.to_path_buf()) {
            let mut dir = path.parent().map(|parent| parent.to_path_buf());
            while let Some(current) = dir {
                if !current.starts_with(&root) {
                    break;
                }
                self.workspace.expand_dir(&current);
                dir = current.parent().map(|parent| parent.to_path_buf());
            }
        }
        self.explorer_selected = Some(path.clone());
        self.reveal_target = Some(path);
        cx.notify();
    }

    /// 危险操作确认框：标题、说明与「取消 / 确认」。
    pub(super) fn render_confirm_dialog(
        &self,
        request: ConfirmRequest,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let confirm_label = match &request.action {
            ConfirmAction::ReplaceAll => "全部替换",
            ConfirmAction::CheckoutBranch(_) => "签出",
            ConfirmAction::DeleteBranch(_) => "删除",
            ConfirmAction::RollbackFile(_) => "确认回滚",
            ConfirmAction::MergeBranch(_) => "合并",
            ConfirmAction::GitCommand(_) => "确认",
            ConfirmAction::DeleteDbGroup(_) => "删除",
            ConfirmAction::DeleteDbConnection(_) => "删除",
        };
        let choose = request.choose;
        let confirm_label = if choose { "更新" } else { confirm_label };
        let alternate_label = request
            .alternate
            .as_ref()
            .map(|(label, _)| *label)
            .unwrap_or("");
        let selected_alternate = self.confirm_choice;
        let radio = |id: &'static str, label: &'static str, selected: bool, p: Palette| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(5.))
                .border_1()
                .border_color(if selected {
                    p.accent.opacity(0.7)
                } else {
                    p.border
                })
                .bg(if selected { p.tint } else { p.surface2 })
                .cursor_pointer()
                .text_size(ui_px(12.))
                .hover(move |style| style.bg(p.hover))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(14.))
                        .rounded_full()
                        .border_1()
                        .border_color(if selected {
                            p.accent
                        } else {
                            p.fg_muted.opacity(0.5)
                        })
                        .when(selected, |this| {
                            this.child(div().size(px(7.)).rounded_full().bg(p.accent))
                        }),
                )
                .child(label)
        };
        let primary_radio = radio(
            "confirm-choice-merge",
            "合并（merge）",
            !selected_alternate,
            p,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.confirm_choice = false;
            cx.notify();
        }));
        let alternate_radio = radio(
            "confirm-choice-rebase",
            alternate_label,
            selected_alternate,
            p,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.confirm_choice = true;
            cx.notify();
        }));
        div()
            .id("confirm-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(120.))
            .bg(p.overlay)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.confirm_dialog_close(cx)),
            )
            .child(
                div()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .w(px(460.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(12.))
                    .rounded(px(7.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(request.title))
                    .child(div().text_size(ui_px(12.)).child(request.message))
                    .when(choose, |this| {
                        this.child(
                            h_flex()
                                .gap(px(8.))
                                .child(primary_radio)
                                .child(alternate_radio),
                        )
                    })
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .justify_end()
                            .child(
                                div()
                                    .id("confirm-cancel")
                                    .px(px(12.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .bg(p.surface2)
                                    .text_size(ui_px(12.))
                                    .cursor_pointer()
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.confirm_dialog_close(cx)),
                                    )
                                    .child("取消"),
                            )
                            .child(
                                div()
                                    .id("confirm-ok")
                                    .px(px(12.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .bg(p.accent)
                                    .text_color(gpui::white())
                                    .text_size(ui_px(12.))
                                    .cursor_pointer()
                                    .on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.confirm_dialog_accept(cx)
                                        }),
                                    )
                                    .child(confirm_label),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// 拖拽重排标签（把 `from` 位置的标签移动到 `to` 位置，保持活动标签不变）。
    pub(super) fn reorder_tabs(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let active_id = self.tabs.get(self.active_tab).map(|tab| tab.id);
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        if let Some(active_id) = active_id
            && let Some(index) = self.tabs.iter().position(|tab| tab.id == active_id)
        {
            self.active_tab = index;
        }
        cx.notify();
    }

    /// 按窗口实际宽度计算标签栏能放下几个标签（至少 1 个），记录到 `visible_tab_count`。
    pub(super) fn fit_tab_limit(&mut self, window: &mut Window) -> (usize, bool, f32) {
        let total = f32::from(window.viewport_size().width);
        // 固定占用：标签栏左内边距 8 + 窗口按钮组 88（3×28 + 2×2 间距）+ 右内边距 4
        let mut reserved = 8. + 88. + 4.;
        if !self.focus_mode {
            reserved += ACTIVITY_WIDTH;
            if self.side_open {
                reserved += self.sidebar_width;
            }
        }
        // 标签条相邻标签间距 2
        let base_overhead = 2.;
        let font_size = ui_px(12.);
        let widths: Vec<f32> = self
            .tabs
            .iter()
            .map(|tab| tab_occupancy(window, &tab.title, tab.dirty, font_size))
            .collect();
        // 相邻标签间距与「更多标签」按钮预留（26px 按钮 + 16px 间距）
        const GAP: f32 = 2.;
        const MORE_RESERVE: f32 = 26. + 16.;
        let available = (total - reserved - base_overhead).max(0.);
        let required = widths.iter().map(|w| w + GAP).sum::<f32>();
        let mut squeezes = false;
        let count = if required <= available {
            // 全部按自然宽度放得下，不需要「更多标签」按钮
            self.tabs.len()
        } else {
            let room = (available - MORE_RESERVE).max(0.);
            let mut used = 0f32;
            let mut placed = 0usize;
            for (index, width) in widths.iter().enumerate() {
                let w = width + GAP;
                let left = room - used;
                if w <= left {
                    used += w;
                    placed += 1;
                    continue;
                }
                // 剩余空间不足一个标签：够它的一半就压缩放入；不够则该标签进「更多标签」
                if index + 1 < self.tabs.len() && left >= width * 0.5 {
                    placed += 1;
                    squeezes = true;
                    self.tab_squeeze_width = left;
                }
                break;
            }
            placed.clamp(1, self.tabs.len())
        };
        let count = count.max(1).min(self.tabs.len().max(1));
        self.visible_tab_count = count;
        self.tab_squeeze = squeezes && count > 0;
        (
            count,
            self.tab_squeeze,
            if squeezes { self.tab_squeeze_width } else { 0. },
        )
    }

    pub(super) fn render_tabbar(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // 标签栏可见容量：按窗口实际宽度与各标签宽度计算，尽量把标签铺满标签栏；
        // 超出部分收进右侧「更多标签」下拉。
        let (visible_limit, squeeze_last, squeeze_width) = self.fit_tab_limit(window);
        let title_font = ui_font(&ui_font_family_from_app(&self.settings, cx));
        let mut strip = h_flex()
            .id("tab-strip")
            .flex_none()
            .min_w(px(0.))
            .items_center()
            .justify_start()
            .gap(px(2.))
            .h_full();

        for index in 0..self.tabs.len().min(visible_limit) {
            let active = self.active_tab == index;
            let hovered = self.tab_hover == Some(index);
            let transient = self.tabs[index].transient;
            let squeeze = squeeze_last && index + 1 == visible_limit;
            let tip_title = self.tabs[index].title.clone();
            // 标题按可用宽度截断为「文件名前段…扩展名」（放得下时原样显示）
            let label = if self.tabs[index].dirty {
                format!("● {}", self.tabs[index].title)
            } else {
                self.tabs[index].title.clone()
            };
            let max_width = if squeeze {
                (squeeze_width - TAB_CHROME_WIDTH).max(0.)
            } else {
                TAB_MAX_TITLE_WIDTH
            };
            let title = fit_tab_title(window, &label, max_width, title_font.clone(), ui_px(12.));
            let can_close = true;
            let tab_icon = tab_icon_element(&self.tabs[index], p);
            strip = strip.child(
                div()
                    .id(("tab", index))
                    .flex()
                    // 剩余空间够一半时，最后一个可见标签压缩到剩余宽度填满轨道
                    .when(squeeze, |this| this.flex_none().w(px(squeeze_width)))
                    .when(!squeeze, |this| this.flex_none())
                    .items_center()
                    .gap(px(6.))
                    .h(px(28.))
                    .pl(px(10.))
                    .pr(px(6.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(if active {
                        p.accent
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .text_color(if active { p.accent } else { p.fg_muted })
                    .when(active, |this| {
                        this.bg(p.accent_soft).font_weight(FontWeight::MEDIUM)
                    })
                    .hover(move |style| {
                        if !active {
                            style.bg(p.hover).text_color(p.fg2)
                        } else {
                            style
                        }
                    })
                    .tooltip(move |window, cx| Tooltip::new(tip_title.clone()).build(window, cx))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.tab_hover = None;
                            this.context_menu = Some(ContextMenu {
                                kind: ContextMenuKind::Tab { index },
                                x: f32::from(event.position.x) + 2.,
                                y: f32::from(event.position.y) + 16.,
                            });
                            cx.notify();
                        }),
                    )
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            if this.tab_hover != Some(index) {
                                this.tab_hover = Some(index);
                                cx.notify();
                            }
                        } else if this.tab_hover == Some(index) {
                            this.tab_hover = None;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            // 双击临时标签：固定为正式标签
                            if event.click_count >= 2
                                && this.tabs.get(index).is_some_and(|tab| tab.transient)
                            {
                                this.tabs[index].transient = false;
                            }
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.switch_tab(index, window, cx);
                    }))
                    .on_drag(TabDrag { from: index }, |drag, _, _, cx| {
                        cx.new(|_| TabDragPreview {
                            label: format!("标签 {}", drag.from + 1),
                        })
                    })
                    .on_drop(cx.listener(move |this, drag: &TabDrag, _, cx| {
                        this.reorder_tabs(drag.from, index, cx);
                        cx.notify();
                    }))
                    .child(tab_icon)
                    .child(
                        div()
                            .when(squeeze, |this| this.flex_1().min_w(px(0.)))
                            .when(!squeeze, |this| this.flex_none())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(ui_px(12.))
                            .when(transient, |this| this.italic())
                            .child(title),
                    )
                    .when(can_close, |this| {
                        // v2：悬停或选中标签时都显示关闭按钮
                        if hovered || active {
                            this.child(
                                div()
                                    .id(("tab-close", index))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(18.))
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .text_color(p.fg_muted)
                                    .hover(move |style| {
                                        style.bg(p.accent.opacity(0.14)).text_color(p.fg)
                                    })
                                    .on_click(cx.listener(
                                        move |this, event: &gpui::ClickEvent, window, cx| {
                                            // 双击不关闭标签（避免双击固定时误关闭）
                                            if event.click_count() > 1 {
                                                return;
                                            }
                                            cx.stop_propagation();
                                            this.close_tab(index, window, cx);
                                        },
                                    ))
                                    .child(Icon::new(IconName::X).with_size(px(11.))),
                            )
                        } else {
                            // 预留关闭按钮位置，悬停时标签宽度不跳动
                            this.child(div().size(px(18.)))
                        }
                    }),
            );
        }
        let dark = self.dark;
        let left = if self.focus_mode {
            Some(
                div()
                    .id("focus-exit")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(32.))
                    .m(px(6.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(move |style| style.opacity(0.85))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.focus_mode = false;
                        this.focus_handle.focus(window, cx);
                        cx.notify();
                    }))
                    .child(gpui::img(app_icon_image(dark)).size(px(32.))),
            )
        } else {
            None
        };

        // 首标签左边距 = 标签条左侧内边距（8px），窗口按钮组贴右并保留 4px 内边距。
        h_flex()
            .id("tabbar")
            .relative()
            .w_full()
            .h(px(TABBAR_HEIGHT))
            .flex_shrink_0()
            .pl(px(8.))
            .pr(px(14.))
            .bg(p.bg)
            .border_b_1()
            .border_color(p.border.opacity(0.7))
            .when_some(left, |this, left| this.child(left))
            .child(
                // 标签条：可收缩，空间不足时由它让位，不挤压右侧按钮
                div()
                    .id("tab-strip-area")
                    .flex_shrink(1.)
                    .min_w(px(0.))
                    .h_full()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(strip),
            )
            // 「更多标签」：独立节点，永不收缩，不会被裁切
            .when(self.tabs.len() > visible_limit, |this| {
                this.child(
                    div()
                        .id("tab-overflow-wrap")
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(26.))
                        .h_full()
                        .occlude()
                        .child(self.render_tab_overflow_button(p, cx)),
                )
            })
            // 其余空间作为窗口拖动区，把窗口按钮固定在最右
            .child(
                div()
                    .id("tabbar-drag-space")
                    .flex_1()
                    .min_w(px(11.))
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                h_flex()
                    .gap(px(2.))
                    .flex_shrink_0()
                    .child(window_button(
                        "win-min",
                        WindowControlArea::Min,
                        IconName::Minus,
                        gpui::transparent_black(),
                        p.fg2,
                        p.hover,
                        p.fg,
                    ))
                    .child(window_button(
                        "win-max",
                        WindowControlArea::Max,
                        IconName::Square,
                        gpui::transparent_black(),
                        p.fg2,
                        p.hover,
                        p.fg,
                    ))
                    .child(window_button(
                        "win-close",
                        WindowControlArea::Close,
                        IconName::X,
                        gpui::transparent_black(),
                        p.fg2,
                        p.danger,
                        gpui::white(),
                    )),
            )
    }

    /// 标签溢出下拉按钮（弹层由根容器单独绘制，避免被 WebView2 覆盖）。
    pub(super) fn render_tab_overflow_button(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.tab_overflow_open;
        div()
            .id("tab-overflow-btn")
            .flex()
            .items_center()
            .justify_center()
            .size(px(26.))
            .rounded(px(5.))
            .cursor_pointer()
            .occlude()
            .text_color(if open { p.fg } else { p.fg2 })
            .when(open, |this| this.bg(p.tint).text_color(p.accent_text))
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .on_click(cx.listener(|this, _, _, cx| {
                this.tab_overflow_open = !this.tab_overflow_open;
                this.sync_preview_visibility(cx);
                cx.notify();
            }))
            .child(Icon::new(IconName::ChevronDown).with_size(px(14.)))
    }

    /// 标签溢出下拉弹层：在根容器层绘制（位于所有内容与预览之上）。
    pub(super) fn render_tab_overflow_popup(
        &mut self,
        p: Palette,
        visible_limit: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hidden: Vec<(usize, String, bool, bool, gpui::AnyElement)> = self
            .tabs
            .iter()
            .enumerate()
            .skip(visible_limit)
            .map(|(index, tab)| {
                (
                    index,
                    tab.title.clone(),
                    tab.dirty,
                    tab.transient,
                    tab_icon_element(tab, p),
                )
            })
            .collect();
        let mut menu = div()
            .id("tab-overflow-menu")
            .absolute()
            .top(px(TABBAR_HEIGHT + 2.))
            .right(px(108.))
            .w(px(220.))
            .max_h(px(360.))
            .overflow_y_scroll()
            .p(px(4.))
            .rounded(px(7.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border_strong)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(1.))
            .occlude();
        for (index, title, dirty, transient, icon) in hidden {
            let active = index == self.active_tab;
            let hovered = self.tab_overflow_hover == Some(index);
            let label = if dirty { format!("● {title}") } else { title };
            menu = menu.child(
                div()
                    .id(("tab-overflow-item", index))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(8.))
                    .pr(px(4.))
                    .py(px(5.))
                    .rounded(px(3.))
                    .text_size(ui_px(12.5))
                    .cursor_pointer()
                    .text_color(p.fg)
                    .when(active, |this| {
                        this.bg(p.tint)
                            .text_color(p.accent_text)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            if this.tab_overflow_hover != Some(index) {
                                this.tab_overflow_hover = Some(index);
                                cx.notify();
                            }
                        } else if this.tab_overflow_hover == Some(index) {
                            this.tab_overflow_hover = None;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            // 保留下拉（右键菜单仍能看到所在条目）
                            this.context_menu = Some(ContextMenu {
                                kind: ContextMenuKind::Tab { index },
                                x: f32::from(event.position.x) + 2.,
                                y: f32::from(event.position.y) + 16.,
                            });
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.tab_overflow_open = false;
                        this.tab_overflow_hover = None;
                        this.switch_tab(index, window, cx);
                    }))
                    .child(icon)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .when(transient, |this| this.italic())
                            .child(label),
                    )
                    .when(hovered, |this| {
                        this.child(
                            div()
                                .id(("tab-overflow-close", index))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(20.))
                                .ml(px(2.))
                                .flex_shrink_0()
                                .rounded(px(3.))
                                .cursor_pointer()
                                .text_color(p.fg_muted)
                                .hover(move |style| style.bg(p.hover).text_color(p.fg))
                                .on_click(cx.listener(
                                    move |this, event: &gpui::ClickEvent, window, cx| {
                                        if event.click_count() > 1 {
                                            return;
                                        }
                                        cx.stop_propagation();
                                        this.tab_overflow_hover = None;
                                        this.close_tab(index, window, cx);
                                    },
                                ))
                                .child(Icon::new(IconName::X).with_size(px(11.))),
                        )
                    })
                    .when(!hovered, |this| {
                        // 预留关闭按钮位置，悬停时行宽不跳动
                        this.child(div().size(px(20.)).ml(px(2.)).flex_shrink_0())
                    }),
            );
        }
        menu
    }

    pub(super) fn render_breadcrumb_for(
        &self,
        path: &Path,
        title: &str,
        p: Palette,
    ) -> impl IntoElement {
        let mut crumbs: Vec<String> = Vec::new();
        if let Some(root) = self.workspace.root() {
            let relative = crate::workspace::relative_path(root, path);
            crumbs = relative.split('/').map(ToOwned::to_owned).collect();
        } else {
            crumbs.push(title.to_owned());
        }
        let mut bar = h_flex()
            .gap(px(6.))
            .min_w(px(0.))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_color(p.fg_muted)
            .text_size(ui_px(12.));
        let total = crumbs.len();
        for (index, crumb) in crumbs.into_iter().enumerate() {
            if index > 0 {
                bar = bar.child("›");
            }
            if index + 1 == total {
                bar = bar.child(div().text_color(p.fg2).child(crumb));
            } else {
                bar = bar.child(crumb);
            }
        }
        bar
    }

    pub(super) fn render_overlay(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut panel = div()
            .id("overlay-panel")
            .w(px(560.))
            .max_h(px(460.))
            .flex()
            .flex_col()
            .rounded(px(9.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border_strong)
            .shadow_lg()
            .p(px(10.))
            .gap(px(8.))
            .occlude()
            .child(Input::new(&self.overlay_query));

        let mut list = div()
            .id("overlay-list")
            .flex()
            .flex_col()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(2.));

        let query = self.overlay_query.read(cx).value().to_string();
        match self.overlay {
            OverlayMode::QuickOpen | OverlayMode::SplitOpen => {
                if self.quick_items.is_empty() {
                    list = list.child(
                        div()
                            .p(px(12.))
                            .text_color(p.fg_muted)
                            .child("没有匹配的文件"),
                    );
                }
                for (index, item) in self.quick_items.iter().enumerate() {
                    let selected = index == self.overlay_selected;
                    let path = item.path.clone();
                    let relative = item.relative.clone();
                    list = list.child(
                        div()
                            .id(("quick-item", index))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(8.))
                            .py(px(5.))
                            .rounded(px(3.))
                            .text_size(ui_px(13.))
                            .cursor_pointer()
                            .when(selected, |this| {
                                this.bg(p.tint)
                                    .text_color(p.accent_text)
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .hover(move |style| style.bg(p.hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let split = this.overlay == OverlayMode::SplitOpen;
                                this.overlay = OverlayMode::None;
                                if split {
                                    this.pending_split_right = Some(path.clone());
                                } else {
                                    this.pending_open = Some(path.clone());
                                }
                                cx.notify();
                            }))
                            .child(relative),
                    );
                }
            }
            OverlayMode::Command => {
                let commands = self.filter_commands(&query);
                if commands.is_empty() {
                    list = list.child(
                        div()
                            .p(px(12.))
                            .text_color(p.fg_muted)
                            .child("没有匹配的命令"),
                    );
                }
                for (index, entry) in commands.iter().enumerate() {
                    let selected = index == self.overlay_selected;
                    let action = entry.action;
                    list = list.child(
                        div()
                            .id(("command-item", index))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .when(selected, |this| this.bg(p.row_selected).text_color(p.fg))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.overlay = OverlayMode::None;
                                this.run_command(action, cx);
                            }))
                            .child(div().flex_1().child(entry.label))
                            .child(
                                div()
                                    .text_size(ui_px(11.))
                                    .text_color(p.fg_muted)
                                    .child(entry.shortcut),
                            ),
                    );
                }
            }
            OverlayMode::None => {}
        }
        panel = panel.child(list);

        div()
            .id("overlay-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(80.))
            .bg(p.overlay)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.close_overlay(window, cx);
                }),
            )
            .child(
                div()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(panel),
            )
    }

    /// 当前选中的文件夹相对路径（选中文件时取所在目录）。
    pub(super) fn selected_dir_relative(&self) -> String {
        let Some(root) = self.workspace.root() else {
            return String::new();
        };
        let Some(path) = self.explorer_selected.as_deref() else {
            return String::new();
        };
        if path.is_dir() {
            crate::workspace::relative_path(root, path)
        } else {
            path.parent()
                .map(|parent| crate::workspace::relative_path(root, parent))
                .unwrap_or_default()
        }
    }

    pub(super) fn prompt_new_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.root().is_none() {
            self.prompt_open_folder(cx);
            return;
        }
        let base = self.selected_dir_relative();
        let path_label = format!("新建文件 → {}", self.prompt_target_path(&base));
        self.open_prompt_with_dynamic_title(
            path_label,
            "文件名，如 NewFile.java",
            "",
            PromptAction::NewFile(base),
            window,
            cx,
        );
    }

    pub(super) fn prompt_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.root().is_none() {
            self.prompt_open_folder(cx);
            return;
        }
        let base = self.selected_dir_relative();
        let path_label = format!("新建文件夹 → {}", self.prompt_target_path(&base));
        self.open_prompt_with_dynamic_title(
            path_label,
            "文件夹名，如 new-folder",
            "",
            PromptAction::NewFolder(base),
            window,
            cx,
        );
    }

    pub(super) fn prompt_rename(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_dir = path.is_dir();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        self.open_prompt(
            "重命名",
            "新名称",
            &name,
            PromptAction::Rename(path),
            window,
            cx,
        );
        // 文件默认只选中主文件名（不含扩展名），文件夹选中整个名称
        let select_len = if is_dir {
            name.len()
        } else {
            name.rsplit_once('.')
                .filter(|(stem, _)| !stem.is_empty())
                .map(|(stem, _)| stem.len())
                .unwrap_or(name.len())
        };
        self.prompt_input
            .update(cx, |state, cx| state.set_selected_range(0..select_len, cx));
    }

    /// 新建目标目录的可读路径（工作区相对路径前补工作区名）。
    pub(super) fn prompt_target_path(&self, base: &str) -> String {
        let root_name = self.workspace.name();
        if base.is_empty() {
            format!("{root_name}/")
        } else {
            format!("{root_name}/{base}/")
        }
    }

    pub(super) fn prompt_delete(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = window;
        let rx = window.prompt(
            gpui::PromptLevel::Warning,
            "删除文件？",
            Some(&format!("{} 将被永久删除", path.display())),
            &[
                gpui::PromptButton::ok("删除"),
                gpui::PromptButton::cancel("取消"),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(0) = rx.await {
                let _ = this.update(cx, |shell, cx| {
                    if let Err(err) = shell.workspace.delete(&path) {
                        shell.show_toast(format!("删除失败：{err}"));
                    } else {
                        shell.workspace.refresh_file_index();
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn open_prompt(
        &mut self,
        title: &'static str,
        placeholder: &'static str,
        initial: &str,
        action: PromptAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_prompt_with_dynamic_title(
            title.to_owned(),
            placeholder,
            initial,
            action,
            window,
            cx,
        );
    }

    /// 与 `open_prompt` 相同，但标题是运行时生成的动态文本（用于显示具体目标路径）。
    pub(super) fn open_prompt_with_dynamic_title(
        &mut self,
        title: String,
        placeholder: &'static str,
        initial: &str,
        action: PromptAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prompt_state = Some(InputPrompt {
            title: title.into(),
            action,
        });
        // 输入浮层打开时隐藏 WebView2，避免子窗口盖住对话框
        self.sync_preview_visibility(cx);
        let placeholder: SharedString = placeholder.to_owned().into();
        self.prompt_input.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
            state.set_value(initial.to_owned(), window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    pub(super) fn close_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_state = None;
        self.sync_preview_visibility(cx);
        self.prompt_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.focus_editor(window, cx);
        cx.notify();
    }

    pub(super) fn confirm_prompt(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.prompt_state.clone() else {
            return;
        };
        let value = self.prompt_input.read(cx).value().to_string();
        let value = value.trim().to_owned();
        if value.is_empty() {
            return;
        }
        match prompt.action {
            PromptAction::NewFile(base) => {
                let relative = if base.is_empty() {
                    value.clone()
                } else {
                    format!("{}/{}", base.trim_end_matches('/'), value)
                };
                match self.workspace.create_file(&relative) {
                    Ok(path) => {
                        // 工作区配置可指定新文件的默认字符集与换行符（非 UTF-8 时写入 BOM / 编码）
                        let (encoding, eol) = self.default_file_encoding();
                        let _ = crate::text_io::write_text(&path, "", &encoding, eol == "CRLF");
                        self.workspace.refresh_file_index();
                        self.pending_open = Some(path);
                    }
                    Err(err) => self.show_toast(format!("新建文件失败：{err}")),
                }
            }
            PromptAction::NewFolder(base) => {
                let relative = if base.is_empty() {
                    value.clone()
                } else {
                    format!("{}/{}", base.trim_end_matches('/'), value)
                };
                match self.workspace.create_dir(&relative) {
                    Ok(_) => self.workspace.refresh_file_index(),
                    Err(err) => self.show_toast(format!("新建文件夹失败：{err}")),
                }
            }
            PromptAction::BrowserNavigate(index) => {
                if let Some(TabContent::Browser { view, url }) =
                    self.tabs.get_mut(index).map(|tab| &mut tab.content)
                {
                    *url = value.clone();
                    view.update(cx, |view, _| view.navigate_url(&value));
                }
                if let Some(tab) = self.tabs.get_mut(index) {
                    let trimmed = value
                        .trim_start_matches("https://")
                        .trim_start_matches("http://")
                        .to_owned();
                    if !trimmed.is_empty() {
                        tab.title = trimmed;
                    }
                }
            }
            // 输入的是新名称，拼接原所在目录得到新路径
            PromptAction::Rename(path) => {
                let parent = path
                    .parent()
                    .and_then(|parent| {
                        parent
                            .strip_prefix(self.workspace.root().unwrap_or(&path))
                            .ok()
                    })
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let new_relative = if parent.is_empty() {
                    value.clone()
                } else {
                    format!("{parent}/{}", value.trim_start_matches(['/', '\\']))
                };
                match self.workspace.rename(&path, &new_relative) {
                    Ok(_) => {
                        self.workspace.refresh_file_index();
                        for tab in &mut self.tabs {
                            if tab.path.as_deref() == Some(path.as_path())
                                && let Some(root) = self.workspace.root().map(Path::to_path_buf)
                            {
                                tab.path = Some(root.join(&new_relative));
                            }
                        }
                    }
                    Err(err) => self.show_toast(format!("重命名失败：{err}")),
                }
            }
            PromptAction::NewBranch => {
                let Some(root) = self.git.root.clone() else {
                    return;
                };
                match openstark_git::create_branch(&root, &value) {
                    Ok(()) => {
                        self.git.feedback = Some(format!("已切换到新分支 {value}"));
                        self.refresh_git(cx);
                    }
                    Err(err) => self.show_error_notification(format!("新建分支失败：{err}")),
                }
            }
            PromptAction::LspRename => {
                self.perform_rename(value, cx);
            }
            PromptAction::DbNewGroup(parent_id) => {
                let parent = if parent_id.is_empty() {
                    String::new()
                } else {
                    self.db
                        .config
                        .group(&parent_id)
                        .map(|_| parent_id.clone())
                        .unwrap_or_default()
                };
                let id = self.db.config.add_group(value.clone(), parent.clone());
                if !parent.is_empty() {
                    self.db.collapsed.remove(&parent);
                }
                self.db.save(self.data_dir.as_deref());
                self.db.selected = None;
                let _ = id;
            }
            PromptAction::DbRenameGroup(group_id) => {
                self.db.config.rename_group(&group_id, value.clone());
                self.db.save(self.data_dir.as_deref());
            }
            PromptAction::Shortcut(action) => {
                let normalized = value.trim().to_lowercase();
                if normalized.is_empty() {
                    self.show_toast("快捷键不能为空");
                } else {
                    *self.settings.shortcuts.get_mut(action) = normalized;
                    self.persist_settings();
                    crate::actions::rebind_shortcuts(&self.settings.shortcuts, cx);
                }
            }
            PromptAction::KnowledgeNewNote => {
                let dir = self.knowledge.shelf_root();
                let _ = std::fs::create_dir_all(&dir);
                let kb = crate::knowledge::KnowledgeBase::load(&dir);
                match kb.create_note(&value) {
                    Ok(relative) => {
                        self.knowledge.reload();
                        self.pending_open = Some(dir.join(&relative));
                        self.knowledge.selected = Some(relative);
                    }
                    Err(err) => self.show_toast(format!("新建笔记失败：{err}")),
                }
            }
            PromptAction::KnowledgeRenameNote(relative) => {
                match self.knowledge.kb.rename_note(&relative, &value) {
                    Ok(new_relative) => {
                        let old_path = self.knowledge.note_path(&relative);
                        let new_path = self.knowledge.note_path(&new_relative);
                        for tab in &mut self.tabs {
                            if tab.path.as_deref() == Some(old_path.as_path()) {
                                tab.path = Some(new_path.clone());
                                tab.title = new_path
                                    .file_name()
                                    .map(|name| format!("{} ⤢", name.to_string_lossy()))
                                    .unwrap_or_else(|| tab.title.clone());
                            }
                        }
                        if self.knowledge.selected.as_deref() == Some(relative.as_str()) {
                            self.knowledge.selected = Some(new_relative);
                        }
                        self.knowledge.reload();
                    }
                    Err(err) => self.show_toast(format!("重命名失败：{err}")),
                }
            }
            PromptAction::RemoteNewFile => {
                let relative = value.replace('\\', "/");
                if let Some(session) = self.remote.session.clone() {
                    let workspace = session.workspace.clone();
                    let task = cx
                        .background_executor()
                        .spawn(async move { workspace.create_file(&relative) });
                    cx.spawn(async move |this, cx| {
                        let result = task.await;
                        let _ = this.update(cx, |shell, cx| {
                            match result {
                                Ok(()) => shell.reload_remote_tree(cx),
                                Err(err) => shell.show_toast(format!("新建远端文件失败：{err}")),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            PromptAction::RemoteNewFolder => {
                let relative = value.replace('\\', "/");
                if let Some(session) = self.remote.session.clone() {
                    let workspace = session.workspace.clone();
                    let task = cx
                        .background_executor()
                        .spawn(async move { workspace.create_dir(&relative) });
                    cx.spawn(async move |this, cx| {
                        let result = task.await;
                        let _ = this.update(cx, |shell, cx| {
                            match result {
                                Ok(()) => shell.reload_remote_tree(cx),
                                Err(err) => shell.show_toast(format!("新建远端文件夹失败：{err}")),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            PromptAction::RemoteRename(from) => {
                let to = value.replace('\\', "/");
                if let Some(session) = self.remote.session.clone() {
                    let workspace = session.workspace.clone();
                    let task = cx
                        .background_executor()
                        .spawn(async move { workspace.rename(&from, &to) });
                    cx.spawn(async move |this, cx| {
                        let result = task.await;
                        let _ = this.update(cx, |shell, cx| {
                            match result {
                                Ok(()) => shell.reload_remote_tree(cx),
                                Err(err) => shell.show_toast(format!("重命名远端文件失败：{err}")),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            PromptAction::GitLogSearch => {
                self.git.log_query = value.clone();
                self.search_git_log(cx);
            }
            PromptAction::RemoteNewBranch => {
                self.call_remote_git(
                    "git_create_branch",
                    serde_json::json!({ "name": value }),
                    move |shell, result| match result {
                        Ok(_) => shell.git.feedback = Some(format!("已切换到新分支 {value}")),
                        Err(err) => shell.show_error_notification(format!("新建分支失败：{err}")),
                    },
                    cx,
                );
            }
            PromptAction::NewBranchFrom(base) => {
                let Some(root) = self.git.root.clone() else {
                    return;
                };
                match openstark_git::git_cli(&root, &["checkout", "-b", &value, &base]) {
                    Ok(_) => {
                        self.git.feedback = Some(format!("已从 {base} 新建并切换到 {value}"));
                        self.refresh_git(cx);
                    }
                    Err(err) => self.show_toast(format!("新建分支失败：{err}")),
                }
            }
            PromptAction::CheckoutRef => {
                self.checkout_branch_action(value, cx);
            }
        }
        self.prompt_state = None;
        cx.notify();
    }
}

/// 右键菜单目标。
#[derive(Clone)]
pub(super) enum ContextMenuKind {
    /// 资源管理器文件/文件夹。
    Tree { path: PathBuf, is_dir: bool },
    /// 资源管理器空白处（作用于工作区根目录）。
    TreeRoot,
    /// 标签页。
    Tab { index: usize },
    /// Git 侧栏更改列表中的文件。
    GitChange { file: String },
    /// 数据库侧栏连接。
    DbConnection { connection_id: String },
    /// 数据库侧栏分组。
    DbGroup { group_id: String },
}

/// 待确认的切换工作区目标。
#[derive(Clone)]
pub(super) enum WorkspaceTarget {
    Local(PathBuf),
    Remote(RemoteConnection),
}

/// 右键菜单状态（窗口坐标）。
#[derive(Clone)]
pub(super) struct ContextMenu {
    pub(super) kind: ContextMenuKind,
    pub(super) x: f32,
    pub(super) y: f32,
}

/// 侧栏拖动调宽载荷。
#[derive(Clone, Copy)]
pub(super) struct SidebarDrag;

/// 侧栏拖动时的空预览（无跟随元素）。
pub(super) struct SidebarDragPreview;

/// 标签拖拽载荷。
#[derive(Clone, Copy)]
pub(super) struct TabDrag {
    /// 起始下标。
    from: usize,
}

/// 标签拖拽时的跟随预览。
pub(super) struct TabDragPreview {
    /// 显示文本。
    pub(super) label: String,
}

pub(super) enum TabVisual {
    Editor(&'static str),
    Split,
    Preview(PreviewKind, f32),
    Browser,
    Terminal,
    Settings,
    GitCommit,
    Database,
    Welcome,
}

/// 工作区切换、文件监听与命令面板/覆盖层入口。
impl AppShell {
    /// 当前是否已打开工作区（本地目录、远程会话或仍有标签页）。
    pub(super) fn has_open_workspace(&self) -> bool {
        self.workspace.root().is_some() || self.remote.session.is_some() || !self.tabs.is_empty()
    }

    /// 请求打开本地工作区：当前没有打开任何工作区时直接打开；
    /// 否则弹确认框，由用户选择在此窗口替换还是在新窗口打开。
    pub(super) fn request_open_folder(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.workspace.root() == Some(root.as_path()) {
            return;
        }
        if !self.has_open_workspace() {
            self.open_folder(root, cx);
            return;
        }
        self.workspace_switch = Some(WorkspaceTarget::Local(root));
        cx.notify();
    }

    pub(super) fn cancel_workspace_switch(&mut self, cx: &mut Context<Self>) {
        self.workspace_switch = None;
        cx.notify();
    }

    /// 确认在此窗口打开：替换当前工作区。
    pub(super) fn open_workspace_here(&mut self, cx: &mut Context<Self>) {
        match self.workspace_switch.take() {
            Some(WorkspaceTarget::Local(root)) => self.open_folder(root, cx),
            Some(WorkspaceTarget::Remote(connection)) => self.connect_remote(connection, cx),
            None => (),
        }
    }

    /// 确认在新窗口打开：启动新进程打开目标工作区，当前窗口保持不变。
    pub(super) fn open_workspace_in_new_window(&mut self, cx: &mut Context<Self>) {
        let Some(WorkspaceTarget::Local(root)) = self.workspace_switch.take() else {
            return;
        };
        let launched = std::env::current_exe()
            .map_err(|err| err.to_string())
            .and_then(|exe| {
                std::process::Command::new(exe)
                    .arg(&root)
                    .spawn()
                    .map(|_| ())
                    .map_err(|err| err.to_string())
            });
        if let Err(err) = launched {
            self.show_toast(format!("打开新窗口失败：{err}"));
        }
        cx.notify();
    }

    /// 设置工作区根目录并加载文件树。
    pub fn open_folder(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.remote.session.is_some() {
            self.disconnect_remote(cx);
        }
        self.workspace = Workspace::open_in(self.data_dir.as_deref(), &root);
        self.lsp.set_root(Some(root.clone()));
        self.git.root = Some(root.clone());
        self.git.loaded = false;
        self.panel = Panel::Files;
        self.side_open = true;
        self.refresh_git(cx);
        self.start_workspace_watch(cx);
        self.remember_recent(&root);
        self.refresh_tasks();
        self.outline_symbols.clear();
        self.outline_path = None;
        self.persist_session();
        cx.notify();
    }

    pub(super) fn start_workspace_watch(&mut self, cx: &mut Context<Self>) {
        let Some(events) = self.workspace.events() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let got = events.try_recv().is_ok();
                if !got {
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                    continue;
                }
                while events.try_recv().is_ok() {}
                let _ = this.update(cx, |shell, cx| {
                    shell.workspace.refresh_file_index();
                    shell.refresh_git(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn commands(&self) -> Vec<CommandEntry> {
        vec![
            CommandEntry::new("文件：打开文件夹…", "Ctrl+O", CommandAction::OpenFolder),
            CommandEntry::new("文件：保存", "Ctrl+S", CommandAction::Save),
            CommandEntry::new(
                "搜索：在文件中查找…",
                "Ctrl+Shift+F",
                CommandAction::SearchPanel,
            ),
            CommandEntry::new(
                "查看：切换专注模式",
                "Ctrl+Shift+F",
                CommandAction::ToggleFocusMode,
            ),
            CommandEntry::new("查看：切换侧栏", "Ctrl+B", CommandAction::ToggleSidebar),
            CommandEntry::new(
                "查看：切换主题（深色/亮色）",
                "",
                CommandAction::ToggleTheme,
            ),
            CommandEntry::new("终端：新建终端", "", CommandAction::NewTerminal),
            CommandEntry::new("Git：查看变更", "Ctrl+Shift+K", CommandAction::GitCommit),
            CommandEntry::new("设置：打开设置", "Ctrl+,", CommandAction::OpenSettings),
            CommandEntry::new("知识库：打开知识库", "", CommandAction::OpenKnowledge),
            CommandEntry::new("远程：连接到 WSL / SSH…", "", CommandAction::OpenRemote),
            CommandEntry::new("查看：大纲", "", CommandAction::OpenOutline),
            CommandEntry::new("查看：任务", "", CommandAction::OpenTasks),
            CommandEntry::new("查看：切换分屏", "Ctrl+Alt+S", CommandAction::ToggleSplit),
            CommandEntry::new(
                "Git：切换行 Blame",
                "Ctrl+Alt+B",
                CommandAction::ToggleBlame,
            ),
            CommandEntry::new("帮助：检查更新", "", CommandAction::CheckUpgrade),
            CommandEntry::new("文件：最近工作区", "", CommandAction::OpenRecent),
            CommandEntry::new("帮助：关于 OpenStark", "", CommandAction::About),
        ]
    }

    pub(super) fn filter_commands(&self, query: &str) -> Vec<CommandEntry> {
        let all = self.commands();
        if query.trim().is_empty() {
            return all;
        }
        let mut matched: Vec<(i32, CommandEntry)> = all
            .into_iter()
            .filter_map(|entry| {
                let score = fuzzy_score(entry.label, query).or_else(|| {
                    entry
                        .shortcut
                        .to_lowercase()
                        .contains(&query.to_lowercase())
                        .then_some(10)
                })?;
                Some((score, entry))
            })
            .collect();
        matched.sort_by_key(|item| std::cmp::Reverse(item.0));
        matched.into_iter().map(|(_, entry)| entry).collect()
    }

    /// 快速打开候选项：远端会话时按远端文件过滤，否则按本地工作区。
    pub(super) fn quick_open_items(&self, query: &str) -> Vec<QuickOpenItem> {
        if self.remote.session.is_some() {
            let mut items: Vec<QuickOpenItem> = self
                .remote
                .files
                .iter()
                .filter_map(|relative| {
                    let score = fuzzy_score(relative, query)?;
                    Some(QuickOpenItem {
                        path: PathBuf::from(relative),
                        relative: relative.clone(),
                        score,
                    })
                })
                .collect();
            items.sort_by(|a, b| {
                b.score
                    .cmp(&a.score)
                    .then_with(|| a.relative.cmp(&b.relative))
            });
            items.truncate(200);
            return items;
        }
        self.workspace.fuzzy_files(query)
    }

    pub(super) fn open_overlay(
        &mut self,
        mode: OverlayMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.overlay = mode;
        self.sync_preview_visibility(cx);
        self.overlay_selected = 0;
        self.overlay_query.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        if matches!(mode, OverlayMode::QuickOpen | OverlayMode::SplitOpen) {
            self.quick_items = self.quick_open_items("");
        }
        cx.notify();
    }

    pub(super) fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = OverlayMode::None;
        self.sync_preview_visibility(cx);
        self.overlay_query.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.focus_editor(window, cx);
        cx.notify();
    }

    pub(super) fn focus_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.get(self.active_tab).map(|tab| &tab.content) {
            Some(TabContent::Editor { state, .. }) => {
                let state = state.clone();
                state.update(cx, |state, cx| state.focus(window, cx));
            }
            Some(TabContent::SplitEditor { left, .. }) => {
                let state = left.clone();
                state.update(cx, |state, cx| state.focus(window, cx));
            }
            _ => self.focus_handle.focus(window, cx),
        }
    }

    pub(super) fn overlay_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.overlay_query.read(cx).value().to_string();
        match self.overlay {
            OverlayMode::QuickOpen | OverlayMode::SplitOpen => {
                self.quick_items = self.quick_open_items(&query);
                self.overlay_selected = 0;
            }
            OverlayMode::Command => {
                let count = self.filter_commands(&query).len();
                self.overlay_selected = self.overlay_selected.min(count.saturating_sub(1));
            }
            OverlayMode::None => {}
        }
        cx.notify();
    }

    pub(super) fn execute_overlay(&mut self, cx: &mut Context<Self>) {
        match self.overlay {
            OverlayMode::QuickOpen => {
                if let Some(item) = self.quick_items.get(self.overlay_selected).cloned() {
                    self.overlay = OverlayMode::None;
                    self.sync_preview_visibility(cx);
                    if self.remote.session.is_some() {
                        let relative = item.relative;
                        self.open_remote_file(relative, cx);
                    } else {
                        self.pending_open = Some(item.path);
                    }
                }
            }
            OverlayMode::SplitOpen => {
                if let Some(item) = self.quick_items.get(self.overlay_selected).cloned() {
                    self.overlay = OverlayMode::None;
                    self.sync_preview_visibility(cx);
                    self.pending_split_right = Some(item.path);
                }
            }
            OverlayMode::Command => {
                let query = self.overlay_query.read(cx).value().to_string();
                let commands = self.filter_commands(&query);
                if let Some(entry) = commands.get(self.overlay_selected) {
                    let action = entry.action;
                    self.overlay = OverlayMode::None;
                    self.sync_preview_visibility(cx);
                    self.run_command(action, cx);
                }
            }
            OverlayMode::None => {}
        }
        cx.notify();
    }

    pub(super) fn run_command(&mut self, action: CommandAction, cx: &mut Context<Self>) {
        match action {
            CommandAction::OpenFolder => self.prompt_open_folder(cx),
            CommandAction::Save => self.save_active(cx),
            CommandAction::SearchPanel => {
                self.panel = Panel::Search;
                self.side_open = true;
            }
            CommandAction::ToggleFocusMode => self.focus_mode = !self.focus_mode,
            CommandAction::ToggleSidebar => self.side_open = !self.side_open,
            CommandAction::ToggleTheme => {
                let next = if self.dark {
                    ThemePreference::Light
                } else {
                    ThemePreference::Dark
                };
                self.set_theme_preference(next, cx);
            }
            CommandAction::NewTerminal => {
                self.show_toast("请使用左侧终端图标或 Ctrl+Shift+` 打开终端")
            }
            CommandAction::GitCommit => self.open_git_commit(cx),
            CommandAction::OpenSettings => self.open_settings_tab(cx),
            CommandAction::OpenKnowledge => {
                self.panel = Panel::Knowledge;
                self.side_open = true;
                self.knowledge.reload();
            }
            CommandAction::OpenRemote => {
                self.panel = Panel::Remote;
                self.side_open = true;
            }
            CommandAction::OpenOutline => {
                self.panel = Panel::Outline;
                self.side_open = true;
                self.refresh_outline(cx);
            }
            CommandAction::OpenTasks => {
                self.panel = Panel::Tasks;
                self.side_open = true;
                self.refresh_tasks();
            }
            CommandAction::ToggleSplit => self.toggle_split_editor(cx),
            CommandAction::ToggleBlame => self.toggle_blame(cx),
            CommandAction::CheckUpgrade => {
                self.open_settings_at(SETTINGS_UPDATES, cx);
                self.check_upgrade_async(cx);
            }
            CommandAction::OpenRecent => self.open_settings_at(SETTINGS_RECENT, cx),
            CommandAction::About => self.open_settings_at(SETTINGS_ABOUT, cx),
        }
        cx.notify();
    }
}

impl AppShell {
    /// 侧栏右缘拖动改宽。
    pub(super) fn drag_sidebar_resize(
        &mut self,
        event: &gpui::DragMoveEvent<SidebarDrag>,
        cx: &mut Context<Self>,
    ) {
        if let Some((origin_x, origin_width)) = self.sidebar_drag_origin {
            let next =
                (origin_width + f32::from(event.event.position.x) - origin_x).clamp(180., 460.);
            if (next - self.sidebar_width).abs() > 0.5 {
                self.sidebar_width = next;
                cx.notify();
            }
        }
    }

    /// 根容器左键按下：关闭通知弹层、右键菜单、下拉与主菜单等根层浮层。
    ///
    /// 标签栏内的点击（标签、更多标签按钮）不在这里关闭标签溢出下拉，
    /// 否则会在按钮 `on_click` 之前把刚打开的下拉立刻复位。
    pub(super) fn dismiss_floating_layers(
        &mut self,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let in_tabbar = f32::from(event.position.y) <= TABBAR_HEIGHT;
        self.notif_resize_origin = None;
        if self.notifications_open {
            self.notifications_open = false;
            self.sync_preview_visibility(cx);
            cx.notify();
        }
        if self.context_menu.is_some() {
            self.context_menu = None;
            cx.notify();
        }
        if self.git.diff_menu_open {
            self.git.diff_menu_open = false;
            cx.notify();
        }
        if self.tab_overflow_open && !in_tabbar {
            self.tab_overflow_open = false;
            cx.notify();
        }
        if self.status_dropdown.is_some() {
            self.status_dropdown = None;
            cx.notify();
        }
        if self.memory_panel_open {
            self.memory_panel_open = false;
            cx.notify();
        }
        if self.font_dropdown.is_some() {
            self.font_dropdown = None;
            cx.notify();
        }
        if self.menu_open {
            self.menu_open = false;
            self.menu_sub = None;
            self.sync_preview_visibility(cx);
            cx.notify();
        }
    }

    /// 打开命令面板（根容器快捷键入口）。
    pub(super) fn handle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_overlay(OverlayMode::Command, window, cx);
    }

    /// 打开快速打开（根容器快捷键入口）。
    pub(super) fn handle_quick_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_overlay(OverlayMode::QuickOpen, window, cx);
    }

    /// 新建文件：未打开工作区时先选择文件夹。
    pub(super) fn handle_new_file(&mut self, cx: &mut Context<Self>) {
        if self.workspace.root().is_none() {
            self.prompt_open_folder(cx);
        }
    }
}

impl AppShell {
    /// 文本输入弹窗（新建文件 / 重命名 / 浏览器地址等）。
    pub(super) fn render_prompt_dialog(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        self.prompt_state.as_ref()?;
        let title = self
            .prompt_state
            .as_ref()
            .map(|prompt| prompt.title.clone())
            .unwrap_or_else(|| "".into());
        let prompt_el = div()
            .id("prompt-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(120.))
            .bg(p.overlay)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_prompt(window, cx)),
            )
            .child(
                div()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .w(px(460.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(12.))
                    .rounded(px(7.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(Input::new(&self.prompt_input))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .justify_end()
                            .child(
                                div()
                                    .id("prompt-cancel")
                                    .px(px(12.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .bg(p.surface2)
                                    .text_size(ui_px(12.))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_prompt(window, cx)
                                    }))
                                    .child("取消"),
                            )
                            .child(
                                div()
                                    .id("prompt-ok")
                                    .px(px(12.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .bg(p.accent)
                                    .text_color(gpui::white())
                                    .text_size(ui_px(12.))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        this.confirm_prompt(cx);
                                    }))
                                    .child("确定"),
                            ),
                    ),
            );
        Some(prompt_el.into_any_element())
    }
}

impl Render for SidebarDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Render for TabDragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_component::ActiveTheme as _;
        div()
            .px(px(10.))
            .py(px(4.))
            .rounded(px(5.))
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .text_size(ui_px(12.))
            .text_color(cx.theme().foreground)
            .opacity(0.85)
            .child(self.label.clone())
    }
}

impl AppShell {
    /// 全局快捷键动作转发（根容器 `on_action` 入口）：按动作所属模块调用处理函数。
    pub(super) fn handle_toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.side_open = !self.side_open;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// 全局快捷键动作转发（根容器 `on_action` 入口）。
    pub(super) fn handle_toggle_focus_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_mode = !self.focus_mode;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }
}

/// 工具栏 / 面板标题图标：连接（Remote）使用 Ant `connections` 链环图标，其余用 `Panel::icon`。
pub(super) fn panel_icon(panel: Panel) -> gpui::AnyElement {
    if panel == Panel::Remote {
        return gpui::svg()
            .path(SharedString::from("icons/ant/connections.svg"))
            .size(px(21.))
            .flex_shrink_0()
            .into_any_element();
    }
    Icon::new(panel.icon())
        .with_size(px(21.))
        .into_any_element()
}
