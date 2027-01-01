use super::*;

/// 诊断严重度转为数字编码（1 错误 / 2 警告 / 3 信息 / 4 提示）。
pub(crate) fn severity_code(severity: Option<lsp_types::DiagnosticSeverity>) -> u8 {
    match severity {
        Some(lsp_types::DiagnosticSeverity::ERROR) => 1,
        Some(lsp_types::DiagnosticSeverity::WARNING) => 2,
        Some(lsp_types::DiagnosticSeverity::INFORMATION) => 3,
        Some(lsp_types::DiagnosticSeverity::HINT) => 4,
        _ => 1,
    }
}

/// 问题面板条目（来自本地或远端 LSP 诊断）。
pub(crate) struct ProblemItem {
    path: PathBuf,
    relative: String,
    line: usize,
    column: usize,
    /// 1 错误 / 2 警告 / 3 信息 / 4 提示。
    severity: u8,
    message: String,
    remote: bool,
}

impl AppShell {
    /// 内存详细查看器：列出占用最高的进程。
    pub(crate) fn render_memory_panel(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let total: f32 = self.memory_processes.iter().map(|(_, mb)| *mb).sum();
        let mut list = div()
            .id("memory-panel-list")
            .flex()
            .flex_col()
            .gap(px(1.))
            .max_h(px(320.))
            .overflow_y_scroll();
        for (index, (name, mb)) in self.memory_processes.iter().enumerate().take(40) {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(5.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(p.fg2)
                            .child(SharedString::from(format!("{name}#{index}"))),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(if *mb >= 512. { p.fg } else { p.fg_muted })
                            .child(format!("{mb:.0} M")),
                    ),
            );
        }
        div()
            .id("memory-panel")
            .absolute()
            .bottom(px(STATUS_HEIGHT + 4.))
            .right(px(12.))
            .w(px(320.))
            .p(px(6.))
            .rounded(px(7.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .py(px(6.))
                    .child(
                        div()
                            .text_size(ui_px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!(
                                "内存占用 · 共 {} 个进程 · {:.0} M",
                                self.memory_processes.len(),
                                total
                            )),
                    )
                    .child(
                        div()
                            .id("memory-panel-close")
                            .size(px(18.))
                            .rounded_full()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(p.fg_muted)
                            .hover(move |style| style.bg(p.hover).text_color(p.fg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.memory_panel_open = false;
                                cx.notify();
                            }))
                            .child(Icon::new(IconName::X).with_size(px(11.))),
                    ),
            )
            .child(list)
    }

    pub(super) fn handle_save(&mut self, cx: &mut Context<Self>) {
        self.save_active(cx);
    }

    pub(super) fn handle_close_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab(self.active_tab, window, cx);
    }

    pub(super) fn handle_next_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        let next = (self.active_tab + 1) % self.tabs.len();
        self.switch_tab(next, window, cx);
    }

    pub(super) fn handle_prev_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        let prev = if self.active_tab == 0 {
            self.tabs.len() - 1
        } else {
            self.active_tab - 1
        };
        self.switch_tab(prev, window, cx);
    }

    pub(super) fn handle_toggle_panel(
        &mut self,
        panel: Panel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        if self.panel == panel && self.side_open {
            self.side_open = false;
        } else {
            self.panel = panel;
            self.side_open = true;
        }
        match panel {
            Panel::Git => self.refresh_git(cx),
            Panel::Knowledge => self.knowledge.reload(),
            Panel::Outline => self.refresh_outline(cx),
            Panel::Tasks => self.refresh_tasks(),
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key != "escape" {
            return;
        }
        if self.confirm.is_some() {
            self.confirm = None;
            cx.notify();
            return;
        }
        if self.workspace_switch.is_some() {
            self.cancel_workspace_switch(cx);
            return;
        }
        if self.remote.form.is_some() {
            self.remote.form = None;
            cx.notify();
            return;
        }
        if self.db.form.is_some() {
            self.db.form = None;
            cx.notify();
            return;
        }
        if self.prompt_state.is_some() {
            self.close_prompt(window, cx);
            return;
        }
        if self.overlay != OverlayMode::None {
            self.close_overlay(window, cx);
            return;
        }
        if self.notifications_open {
            self.notifications_open = false;
            self.sync_preview_visibility(cx);
            cx.notify();
            return;
        }
        if self.menu_open {
            self.menu_open = false;
            self.sync_preview_visibility(cx);
            cx.notify();
            return;
        }
        if self.context_menu.is_some() {
            self.context_menu = None;
            cx.notify();
            return;
        }
        if self.git.branch_menu.is_some() {
            self.git.branch_menu = None;
            cx.notify();
            return;
        }
        if self.git.diff_menu_open {
            self.git.diff_menu_open = false;
            cx.notify();
            return;
        }
        if self.git.branch_popover {
            self.git.branch_popover = false;
            cx.notify();
            return;
        }
        if self.find.open {
            self.close_find_bar(window, cx);
            return;
        }
        if self.focus_mode {
            self.focus_mode = false;
            cx.notify();
        }
    }

    /// 重新提取当前活动编辑器的大纲符号。
    pub(crate) fn refresh_outline(&mut self, cx: &Context<Self>) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            self.outline_symbols.clear();
            return;
        };
        let (state, language) = match &tab.content {
            TabContent::Editor { state, language } => (state, *language),
            TabContent::SplitEditor {
                left,
                left_language,
                ..
            } => (left, *left_language),
            _ => {
                self.outline_symbols.clear();
                return;
            }
        };
        let text = state.read(cx).text().to_string();
        self.outline_symbols = outline::extract(language, &text);
        self.outline_path = tab.path.clone();
    }

    pub(super) fn render_outline_panel(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.outline_path.is_none() {
            self.refresh_outline(cx);
        }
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
        let symbols = self.outline_symbols.clone();
        if symbols.is_empty() {
            body = body.child(
                div()
                    .px(px(6.))
                    .py(px(4.))
                    .text_color(p.fg_muted)
                    .text_size(ui_px(11.))
                    .child("当前文件没有可提取的符号"),
            );
            return body;
        }
        let mut list = div()
            .id("outline-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(1.));
        for (index, symbol) in symbols.into_iter().enumerate() {
            let line = symbol.line;
            let color = match symbol.kind {
                SymbolKind::Class => p.accent_text,
                SymbolKind::Method => p.success,
                SymbolKind::Heading => p.fg,
                SymbolKind::Field | SymbolKind::Key => p.fg2,
            };
            list = list.child(
                div()
                    .id(("outline-item", index))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(2. + symbol.depth as f32 * 12.))
                    .pr(px(4.))
                    .h(px(26.))
                    .rounded(px(3.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.goto_outline_line(line, window, cx);
                    }))
                    .child(
                        div()
                            .w(px(12.))
                            .text_color(color)
                            .text_size(ui_px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(symbol.kind.marker()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(p.fg2)
                            .child(symbol.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(ui_px(10.))
                            .text_color(p.fg_muted)
                            .child(format!("{}", symbol.line + 1)),
                    ),
            );
        }
        body.child(list)
    }

    pub(super) fn goto_outline_line(
        &mut self,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = match self.tabs.get(self.active_tab).map(|tab| &tab.content) {
            Some(TabContent::Editor { state, .. }) => Some(state.clone()),
            Some(TabContent::SplitEditor { left, .. }) => Some(left.clone()),
            _ => None,
        };
        if let Some(state) = state {
            state.update(cx, |state, cx| {
                state.set_cursor_position(
                    gpui_component::input::Position::new(line as u32, 0),
                    window,
                    cx,
                );
                state.focus(window, cx);
            });
            cx.notify();
        }
    }

    /// 根据当前工作区重新发现任务。
    pub(crate) fn refresh_tasks(&mut self) {
        if let Some(root) = self.workspace.root().map(Path::to_path_buf) {
            self.tasks = tasks::discover(&root);
        } else {
            self.tasks.clear();
        }
    }

    /// 汇总本地与远端诊断（用于「问题」面板）。
    pub(crate) fn collect_problems(&self, cx: &App) -> Vec<ProblemItem> {
        let mut items = Vec::new();
        for (uri, diagnostics) in self.lsp.all_diagnostics() {
            let Some(path) = lsp_bridge::uri_to_path(uri) else {
                continue;
            };
            let display = self
                .workspace
                .root()
                .map(|root| crate::workspace::relative_path(root, &path))
                .unwrap_or_else(|| path.display().to_string());
            for diagnostic in diagnostics {
                items.push(ProblemItem {
                    path: path.clone(),
                    relative: display.clone(),
                    line: diagnostic.range.start.line as usize,
                    column: diagnostic.range.start.character as usize,
                    severity: severity_code(diagnostic.severity),
                    message: diagnostic.message.clone(),
                    remote: false,
                });
            }
        }
        if let Some(session) = &self.remote.session {
            let root = session.connection.path.trim_end_matches('/').to_owned();
            for (uri, diagnostics) in &self.remote_diagnostics {
                let relative = lsp_bridge::uri_to_path(uri)
                    .map(|path| path.to_string_lossy().replace('\\', "/"))
                    .map(|text| {
                        text.trim_start_matches('/')
                            .strip_prefix(root.trim_start_matches('/'))
                            .map(|rest| rest.trim_start_matches('/').to_owned())
                            .unwrap_or(text)
                    })
                    .unwrap_or_else(|| uri.clone());
                for diagnostic in diagnostics {
                    items.push(ProblemItem {
                        path: PathBuf::from(&relative),
                        relative: relative.clone(),
                        line: diagnostic.range.start.line as usize,
                        column: diagnostic.range.start.character as usize,
                        severity: severity_code(diagnostic.severity),
                        message: diagnostic.message.clone(),
                        remote: true,
                    });
                }
            }
        }
        let _ = cx;
        items.sort_by(|a, b| a.relative.cmp(&b.relative).then(a.line.cmp(&b.line)));
        items
    }

    pub(super) fn render_problems_panel(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let problems = self.collect_problems(cx);
        let errors = problems.iter().filter(|p| p.severity == 1).count();
        let warnings = problems.iter().filter(|p| p.severity == 2).count();
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .px(px(4.))
            .pt(px(4.))
            .pb(px(8.))
            .gap(px(2.))
            .text_size(ui_px(12.));
        body = body.child(
            h_flex()
                .items_center()
                .gap(px(6.))
                .px(px(6.))
                .py(px(2.))
                .text_size(ui_px(11.))
                .text_color(p.fg_muted)
                .child(Icon::new(IconName::CircleAlert).with_size(px(12.)))
                .child(format!("错误 {errors} · 警告 {warnings}")),
        );
        if problems.is_empty() {
            return body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .px(px(16.))
                    .py(px(28.))
                    .text_center()
                    .child(
                        Icon::new(IconName::CircleCheck)
                            .with_size(px(28.))
                            .text_color(p.success),
                    )
                    .child(
                        div()
                            .text_size(ui_px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg2)
                            .child("没有问题"),
                    )
                    .child(
                        div()
                            .text_size(ui_px(12.))
                            .text_color(p.fg_muted)
                            .child("工作区未发现诊断问题"),
                    ),
            );
        }
        // 按文件分组（保持 path 字典序稳定）
        let mut groups: Vec<(PathBuf, String, Vec<ProblemItem>)> = Vec::new();
        for problem in problems {
            if let Some(group) = groups.iter_mut().find(|(path, _, _)| *path == problem.path) {
                group.2.push(problem);
            } else {
                groups.push((
                    problem.path.clone(),
                    problem.relative.clone(),
                    vec![problem],
                ));
            }
        }
        groups.sort_by(|a, b| a.1.cmp(&b.1));
        let mut list = div()
            .id("problems-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(2.));
        for (group_index, (_, relative, items)) in groups.into_iter().enumerate() {
            let collapsed = self.problems_collapsed.contains(&relative);
            let relative_click = relative.clone();
            let file_name = relative.rsplit('/').next().unwrap_or(&relative).to_owned();
            let dir = relative
                .rsplit_once('/')
                .map(|(dir, _)| format!("{dir}/"))
                .unwrap_or_default();
            let header = h_flex()
                .id(("problem-group", group_index))
                .items_center()
                .gap(px(3.))
                .w_full()
                .min_h(px(26.))
                .pl(px(2.))
                .pr(px(6.))
                .rounded(px(3.))
                .cursor_pointer()
                .text_size(ui_px(12.))
                .text_color(p.fg2)
                .hover(move |style| style.bg(p.hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.problems_collapsed.remove(&relative_click) {
                        this.problems_collapsed.insert(relative_click.clone());
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .w(px(16.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(if collapsed {
                                IconName::ChevronRight
                            } else {
                                IconName::ChevronDown
                            })
                            .with_size(px(11.))
                            .text_color(p.fg_muted),
                        ),
                )
                .child(file_type_icon(&file_name))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg)
                        .whitespace_nowrap()
                        .child(file_name),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(ui_px(10.5))
                        .text_color(p.fg_muted)
                        .child(dir),
                )
                .child(
                    div()
                        .flex_none()
                        .h(px(18.))
                        .min_w(px(18.))
                        .px(px(4.))
                        .rounded(px(9.))
                        .bg(p.surface2)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(ui_px(10.))
                        .text_color(p.fg_muted)
                        .child(items.len().to_string()),
                );
            list = list.child(header);
            if collapsed {
                continue;
            }
            for (index, problem) in items.into_iter().enumerate() {
                let (color, icon) = match problem.severity {
                    1 => (p.danger, IconName::CircleAlert),
                    2 => (p.warn, IconName::TriangleAlert),
                    _ => (p.fg_muted, IconName::Info),
                };
                let path = problem.path.clone();
                let relative = problem.relative.clone();
                let line = problem.line;
                let remote = problem.remote;
                list = list.child(
                    div()
                        .id(("problem-item", group_index * 100 + index))
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .w_full()
                        .min_h(px(26.))
                        .pl(px(14.))
                        .pr(px(6.))
                        .rounded(px(3.))
                        .cursor_pointer()
                        .text_size(ui_px(12.))
                        .text_color(p.fg2)
                        .hover(move |style| style.bg(p.hover).text_color(p.fg))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if remote {
                                this.open_remote_file_at(relative.clone(), line, cx);
                            } else {
                                this.jump_to_location(path.clone(), line, window, cx);
                            }
                        }))
                        .child(
                            div()
                                .w(px(16.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_none()
                                .child(Icon::new(icon).with_size(px(13.)).text_color(color)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(problem.message),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family("JetBrains Mono")
                                .text_size(ui_px(11.))
                                .text_color(p.fg_muted)
                                .child(format!("{}:{}", problem.line + 1, problem.column + 1)),
                        ),
                );
            }
        }
        body.child(list)
    }

    pub(super) fn render_tasks_panel(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.tasks.is_empty() && self.workspace.root().is_some() {
            self.refresh_tasks();
        }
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
        if self.workspace.root().is_none() {
            return body.child(
                div()
                    .px(px(6.))
                    .py(px(4.))
                    .text_color(p.fg_muted)
                    .text_size(ui_px(11.))
                    .child("请先打开文件夹"),
            );
        }
        let tasks = self.tasks.clone();
        if tasks.is_empty() {
            body = body.child(
                div()
                    .px(px(6.))
                    .py(px(4.))
                    .text_color(p.fg_muted)
                    .text_size(ui_px(11.))
                    .child("未发现 Maven / Gradle / npm 任务；可在工作区根目录添加 tasks.toml 自定义任务"),
            );
        }
        let mut list = div()
            .id("task-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(2.));
        for (index, task) in tasks.into_iter().enumerate() {
            let task_bg = task.clone();
            list = list.child(
                div()
                    .id(("task-item", index))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .h(px(30.))
                    .rounded(px(3.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run_task(task_bg.clone(), cx);
                    }))
                    .child(
                        Icon::new(IconName::Play)
                            .with_size(px(12.))
                            .text_color(p.accent_text),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(task.label.clone()),
                    )
                    .when(task.custom, |this| {
                        this.child(
                            div()
                                .text_size(ui_px(10.))
                                .text_color(p.fg_muted)
                                .child("自定义"),
                        )
                    }),
            );
        }
        body = body.child(list);
        if let Some(feedback) = &self.task_feedback {
            body = body.child(
                div()
                    .text_size(ui_px(11.))
                    .text_color(p.fg_muted)
                    .child(feedback.clone()),
            );
        }
        body
    }

    /// 在 PTY 终端中运行指定任务，并打开/切换到终端标签。
    pub(crate) fn run_task(&mut self, task: Task, cx: &mut Context<Self>) {
        let Some(root) = self.workspace.root().map(Path::to_path_buf) else {
            return;
        };
        let cwd = tasks::task_cwd(&task, &root);
        let (program, args) = tasks::shell_command(&task);
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let view = cx.new(|cx| {
            let view = TerminalView::new_command(&program, &arg_refs, Some(&cwd));
            view.spawn_refresh(cx);
            view
        });
        let title = format!("任务 · {}", task.label);
        self.task_feedback = Some(format!("已运行 {}", task.label));
        self.push_terminal_view(view, &title, cx);
        cx.notify();
    }

    /// 切换当前活动编辑器标签为左右分屏（再次执行合并回单栏）。
    pub(crate) fn toggle_split_editor(&mut self, cx: &mut Context<Self>) {
        self.pending_split = true;
        cx.notify();
    }

    /// 在渲染阶段应用分屏切换（需要 Window 创建右栏 EditorState）。
    pub(crate) fn apply_pending_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_split = false;
        // 分屏右栏切换到另一文件
        if let Some(path) = self.pending_split_right.take() {
            let is_split = matches!(
                self.tabs.get(self.active_tab).map(|tab| &tab.content),
                Some(TabContent::SplitEditor { .. })
            );
            if !is_split {
                self.pending_open = Some(path);
                cx.notify();
                return;
            }
            if let Ok(text) = std::fs::read_to_string(&path) {
                let language = LanguageKind::from_path(&path);
                let editor_settings = self.settings.editor.clone();
                let new_state = cx.new(|cx| {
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
                        .default_value(text)
                });
                if let Some(tab) = self.tabs.get_mut(self.active_tab)
                    && let TabContent::SplitEditor {
                        right,
                        right_language,
                        right_path,
                        ..
                    } = &mut tab.content
                {
                    *right = new_state;
                    *right_language = language;
                    *right_path = Some(path);
                }
            } else {
                self.show_toast("无法读取右栏文件");
            }
            cx.notify();
            return;
        }
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let action = match &tab.content {
            TabContent::Editor { state, language } => {
                Some((state.clone(), *language, tab.path.clone()))
            }
            TabContent::SplitEditor {
                left,
                left_language,
                left_path,
                ..
            } => Some((left.clone(), *left_language, left_path.clone())),
            _ => None,
        };
        let Some((left, language, path)) = action else {
            self.show_toast("当前标签不支持分屏");
            return;
        };
        let is_split = matches!(
            self.tabs.get(self.active_tab).map(|tab| &tab.content),
            Some(TabContent::SplitEditor { .. })
        );
        if is_split {
            let tab = &mut self.tabs[self.active_tab];
            tab.content = TabContent::Editor {
                state: left,
                language,
            };
            cx.notify();
            return;
        }
        // 右栏新建独立 EditorState（复制当前文本）
        let text = left.read(cx).text().to_string();
        let editor_settings = self.settings.editor.clone();
        let right = cx.new(|cx| {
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
                .default_value(text)
        });
        let tab = &mut self.tabs[self.active_tab];
        tab.content = TabContent::SplitEditor {
            left,
            left_language: language,
            left_path: path.clone(),
            right,
            right_language: language,
            right_path: None,
        };
        cx.notify();
    }

    /// 设置当前 Markdown 标签的显示模式（源码 / 预览 / 分屏）。
    pub(crate) fn set_md_mode(
        &mut self,
        mode: MdMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = self.active_tab;
        if let Some(TabContent::Preview { md_mode, view, .. }) =
            self.tabs.get_mut(index).map(|tab| &mut tab.content)
        {
            *md_mode = mode;
            view.update(cx, |view, _| view.set_active(mode != MdMode::Source));
            self.sync_preview_visibility(cx);
            cx.notify();
            return;
        }
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        tab.md_mode = mode;
        if mode == MdMode::Source {
            self.sync_preview_visibility(cx);
            cx.notify();
            return;
        }
        if let Some(view) = tab.md_preview.clone() {
            if let Some(TabContent::Editor { state, .. }) = self.tabs.get(index).map(|t| &t.content)
            {
                let source = state.read(cx).text().to_string();
                let html = markdown::markdown_to_html(&source);
                view.update(cx, |view, cx| view.set_html(html, cx));
            }
            self.sync_preview_visibility(cx);
            cx.notify();
            return;
        }
        let (html, fallback) = match self.tabs.get(index).map(|t| &t.content) {
            Some(TabContent::Editor { state, .. }) => {
                let source = state.read(cx).text().to_string();
                (
                    markdown::markdown_to_html(&source),
                    markdown::markdown_plain_text(&source),
                )
            }
            _ => return,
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
            view.set_dark(dark);
            view
        });
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.md_preview = Some(view);
        }
        self.sync_preview_visibility(cx);
        let _ = window;
        cx.notify();
    }

    /// 调整当前图片预览的缩放倍数。
    pub(crate) fn adjust_preview_zoom(&mut self, delta: f32, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && let TabContent::Preview { zoom, .. } = &mut tab.content
        {
            *zoom = (*zoom + delta).clamp(0.25, 4.0);
            cx.notify();
        }
    }

    /// 设置当前图片预览的缩放倍数。
    pub(crate) fn set_preview_zoom(&mut self, value: f32, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && let TabContent::Preview { zoom, .. } = &mut tab.content
        {
            *zoom = value.clamp(0.25, 4.0);
            cx.notify();
        }
    }

    /// 切换当前预览的滚动锁定。
    pub(crate) fn toggle_preview_lock(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && let TabContent::Preview { locked, .. } = &mut tab.content
        {
            *locked = !*locked;
            cx.notify();
        }
    }

    /// 设置 HTML 预览是否显示源码（显示源码时隐藏 WebView 子窗口）。
    pub(crate) fn set_preview_show_source(&mut self, value: bool, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && let TabContent::Preview {
                show_source, view, ..
            } = &mut tab.content
        {
            *show_source = value;
            let view = view.clone();
            view.update(cx, |view, _| view.set_active(!value));
            cx.notify();
        }
    }

    /// 同步编辑器滚动位置到当前预览（编辑器首行可见行对应的近似滚动位置）。
    pub(crate) fn sync_editor_to_preview(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let (view, preview_path) = match &tab.content {
            TabContent::Preview {
                view,
                locked: false,
                ..
            } => (view.clone(), tab.path.clone()),
            _ => return,
        };
        // 找到同一源文件的编辑器标签；没有时退回第一个编辑器
        let source = preview_path.as_deref().and_then(|path| {
            self.tabs.iter().find_map(|tab| {
                if tab.path.as_deref() != Some(path) {
                    return None;
                }
                match &tab.content {
                    TabContent::Editor { state, .. } => Some(state.clone()),
                    _ => None,
                }
            })
        });
        let source = source.or_else(|| {
            self.tabs.iter().find_map(|tab| match &tab.content {
                TabContent::Editor { state, .. } => Some(state.clone()),
                _ => None,
            })
        });
        if let Some(state) = source {
            let content_height = state.read(cx).content_height_f64().max(1.0);
            let ratio = (state.read(cx).scroll_y_f64().abs() / content_height).clamp(0.0, 1.0);
            let scroll_height = view.read(cx).scroll_height();
            let target = if scroll_height > 0.0 {
                ratio * f64::from(scroll_height)
            } else {
                ratio * 4000.0
            };
            view.update(cx, |view, _| view.scroll_to(target as f32));
        }
    }
}

impl AppShell {
    /// 预览页滚动 → 反向同步对应的源编辑器（按滚动比例映射到编辑器内容高度）。
    pub(super) fn sync_preview_scroll_to_editor(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return false;
        };
        let (view, preview_path, locked) = match &tab.content {
            TabContent::Preview { view, locked, .. } => (view.clone(), tab.path.clone(), *locked),
            _ => return false,
        };
        let Some((scroll_top, scroll_height, client_height)) = view.read(cx).take_scroll_report()
        else {
            return false;
        };
        if locked {
            return false;
        }
        let max_scroll = (scroll_height - client_height).max(1.0);
        let ratio = (scroll_top / max_scroll).clamp(0.0, 1.0) as f64;
        let Some(preview_path) = preview_path else {
            return false;
        };
        let Some(state) = self.tabs.iter().find_map(|tab| {
            if tab.path.as_deref() != Some(preview_path.as_path()) {
                return None;
            }
            match &tab.content {
                TabContent::Editor { state, .. } => Some(state.clone()),
                _ => None,
            }
        }) else {
            return false;
        };
        let content_height = state.read(cx).content_height_f64();
        if content_height <= 0.0 {
            return false;
        }
        state.update(cx, |state, cx| {
            state.set_scroll_y_f64(-(content_height * ratio), cx);
        });
        true
    }
}
