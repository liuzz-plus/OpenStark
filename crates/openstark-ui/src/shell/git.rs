use super::*;

impl AppShell {
    pub(super) fn open_git_commit(&mut self, cx: &mut Context<Self>) {
        self.git.loaded = false;
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| matches!(tab.content, TabContent::GitCommit))
        {
            self.active_tab = index;
            self.sync_preview_visibility(cx);
            self.refresh_git(cx);
            cx.notify();
            return;
        }
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab {
            id,
            title: "查看变更".into(),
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
            content: TabContent::GitCommit,
        });
        self.active_tab = self.tabs.len() - 1;
        self.sync_preview_visibility(cx);
        self.refresh_git(cx);
        cx.notify();
    }

    pub(super) fn refresh_git(&mut self, cx: &mut Context<Self>) {
        if self.remote.session.is_some() {
            self.refresh_remote_git(cx);
            return;
        }
        let Some(root) = self
            .workspace
            .root()
            .map(Path::to_path_buf)
            .or_else(|| self.git.root.clone())
        else {
            return;
        };
        self.git.root = Some(root.clone());
        match openstark_git::snapshot(&root) {
            Ok(snapshot) => {
                // 工作区可能是仓库的子目录：文件路径用仓库根解析，操作回到工作区根执行
                let repo_root = if snapshot.root.as_os_str().is_empty() {
                    root.clone()
                } else {
                    snapshot.root.clone()
                };
                self.git.repo_root = Some(repo_root.clone());
                self.git.changes = snapshot.changes;
                self.git.branch = snapshot.head_branch.unwrap_or_else(|| "HEAD".into());
                self.git.branches = openstark_git::branches(&root).unwrap_or_default();
                if !self.git.branch.is_empty() && self.git.branch != "HEAD" {
                    let current = self.git.branch.clone();
                    self.git.branch_recent.retain(|item| item != &current);
                    self.git.branch_recent.insert(0, current);
                    self.git.branch_recent.truncate(5);
                }
                self.git.log = openstark_git::log(&root, 50).unwrap_or_default();
                self.git.stashes = openstark_git::stash_list(&root).unwrap_or_default();
                self.git.loaded = true;
                if self.git.selected_file.is_none() {
                    self.git.selected_file = self
                        .git
                        .changes
                        .first()
                        .map(|change| change.path.to_string_lossy().replace('\\', "/"));
                }
                self.refresh_selected_diff(&root);
                if self.git.blame_enabled
                    && let Some(file) = self.git.blame_file.clone()
                    && let Ok(lines) = openstark_git::blame(&repo_root, &file)
                {
                    self.git.blame_lines = lines;
                }
            }
            Err(_) => {
                self.git.repo_root = None;
                self.git.changes.clear();
                self.git.branch = "未检测到 Git 仓库".into();
                self.git.loaded = true;
            }
        }
        let _ = cx;
    }

    pub(super) fn refresh_selected_diff(&mut self, root: &Path) {
        let Some(file) = self.git.selected_file.clone() else {
            self.git.diff = None;
            self.sync_git_diff_model(None);
            return;
        };
        let diff = openstark_git::file_diff_with(root, &file, self.git.ignore_whitespace).ok();
        self.sync_git_diff_model(diff.as_ref());
        self.git.diff = diff;
    }

    /// 把文件 Diff 同步到变更页的并排模型，并重置展开/定位状态。
    pub(super) fn sync_git_diff_model(&mut self, diff: Option<&openstark_git::FileDiff>) {
        self.git.diff_expanded.clear();
        self.git.diff_expand_all = false;
        self.git.diff_change_cursor = 0;
        let path = self.git.selected_file.clone().unwrap_or_default();
        let dark = self.dark;
        self.git_diff_model =
            diff.map(|diff| Rc::new(crate::git_diff::GitDiff::new(diff, &path, dark)));
        self.rebuild_git_diff_view();
        self.git_diff_scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    /// 按当前折叠/展开状态重建差异视图行缓存。
    pub(super) fn rebuild_git_diff_view(&mut self) {
        self.git_diff_view = Rc::new(match &self.git_diff_model {
            Some(model) => model.view(&self.git.diff_expanded, self.git.diff_expand_all),
            None => crate::git_diff::GitDiffView::default(),
        });
    }

    pub(super) fn select_git_file(&mut self, file: String, cx: &mut Context<Self>) {
        if self.git.selected_file.as_deref() != Some(file.as_str()) {
            self.git.diff_change_cursor = 0;
            self.git.diff_expanded.clear();
            self.git.diff_expand_all = false;
        }
        self.git.selected_file = Some(file);
        if self.remote.session.is_some() {
            self.refresh_remote_diff(cx);
        } else if let Some(root) = self.git.root.clone() {
            self.refresh_selected_diff(&root);
        }
        cx.notify();
    }

    /// 提交信息补全：输入末尾的 `@` 触发路径/类名候选，`@query` 时按查询过滤。
    pub(super) fn refresh_commit_suggestions(&mut self, cx: &Context<Self>) {
        let text = self.git_message.read(cx).value().to_string();
        let token_start = text
            .rfind(|ch: char| ch.is_whitespace())
            .map(|index| index + 1)
            .unwrap_or(0);
        let token = &text[token_start..];
        let Some(query) = token.strip_prefix('@') else {
            self.commit_suggestions.clear();
            return;
        };
        let query = query.to_lowercase();
        let mut candidates: Vec<String> = Vec::new();
        for change in &self.git.changes {
            let path = change.path.to_string_lossy().replace('\\', "/");
            if query.is_empty() || path.to_lowercase().contains(&query) {
                candidates.push(path.clone());
            }
        }
        for file in self.workspace.fuzzy_files("") {
            let relative = file.relative.clone();
            if query.is_empty() || relative.to_lowercase().contains(&query) {
                candidates.push(relative);
            }
            if candidates.len() >= 80 {
                break;
            }
        }
        candidates.sort();
        candidates.dedup();
        candidates.truncate(20);
        self.commit_suggestions = candidates;
    }

    /// 插入选中的提交信息补全候选（替换当前 `@token`）。
    pub(super) fn apply_commit_suggestion(
        &mut self,
        candidate: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.git_message.read(cx).value().to_string();
        let token_start = text
            .rfind(|ch: char| ch.is_whitespace())
            .map(|index| index + 1)
            .unwrap_or(0);
        let mut updated = text[..token_start].to_owned();
        updated.push_str(&candidate);
        updated.push(' ');
        self.git_message.update(cx, |state, cx| {
            state.set_value(updated, window, cx);
        });
        self.commit_suggestions.clear();
        cx.notify();
    }

    pub(super) fn git_commit_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        let message = self.git_message.read(cx).value().to_string();
        if message.trim().is_empty() {
            self.show_toast("请填写提交信息");
            cx.notify();
            return;
        }
        if self.remote.session.is_some() {
            let selected: Vec<String> = self.git.checked.iter().cloned().collect();
            let root_text = root.to_string_lossy().into_owned();
            let Some(session) = self.remote.session.clone() else {
                return;
            };
            let handle = session.workspace.handle.clone();
            let message_text = message.trim().to_owned();
            let amend = self.git.amend;
            let task = cx.background_executor().spawn(async move {
                if selected.is_empty() {
                    handle.call("git_stage_all", serde_json::json!({"root": root_text}))?;
                } else {
                    handle.call(
                        "git_stage_selection",
                        serde_json::json!({"root": root_text, "files": selected}),
                    )?;
                }
                handle.call(
                    "git_commit",
                    serde_json::json!({"root": root_text, "message": message_text, "amend": amend}),
                )?;
                Ok::<_, anyhow::Error>(())
            });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |shell, cx| {
                    match result {
                        Ok(()) => {
                            shell.git.feedback = Some("提交成功（远端）".into());
                            shell.git.selected_file = None;
                            shell.git.checked.clear();
                            shell.pending_clear_commit_message = true;
                            shell.refresh_remote_git(cx);
                        }
                        Err(err) => shell.show_error_notification(format!("提交失败：{err}")),
                    }
                    cx.notify();
                });
            })
            .detach();
            cx.notify();
            return;
        }
        // 有勾选时仅提交勾选文件；未勾选任何文件时提交全部变更
        let selected: Vec<String> = self.git.checked.iter().cloned().collect();
        let amend = self.git.amend;
        let result = (|| -> Result<(), openstark_git::GitError> {
            if selected.is_empty() {
                openstark_git::stage_all(&root)?;
            } else {
                openstark_git::stage_selection(&root, &selected)?;
            }
            openstark_git::commit_with(&root, message.trim(), amend)?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.git.amend = false;
                self.git.feedback = Some(if amend {
                    "已修改上次提交".into()
                } else if selected.is_empty() {
                    "提交成功（全部变更）".into()
                } else {
                    format!("提交成功（{} 个文件）", selected.len())
                });
                self.git.message = SharedString::default();
                self.git.selected_file = None;
                self.git.checked.clear();
                self.git_message.update(cx, |state, cx| {
                    state.set_value("", window, cx);
                });
                self.git_sidebar_message.update(cx, |state, cx| {
                    state.set_value("", window, cx);
                });
                self.refresh_git(cx);
            }
            Err(err) => {
                self.show_error_notification(format!("提交失败：{err}"));
            }
        }
        cx.notify();
    }

    /// Git 侧栏：执行简单 git 子命令（pull/push/fetch 等回退命令行）。
    pub(super) fn git_cli_action(&mut self, args: &[&str], cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if let Some(session) = self.remote.session.clone() {
            let handle = session.workspace.handle.clone();
            let root_text = root.to_string_lossy().into_owned();
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            let label = args.join(" ");
            let task = cx.background_executor().spawn(async move {
                handle.call(
                    "git_cli",
                    serde_json::json!({"root": root_text, "args": args}),
                )
            });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |shell, cx| {
                    match result {
                        Ok(value) => {
                            let output = value
                                .get("output")
                                .and_then(|v| v.as_str())
                                .unwrap_or("完成");
                            let summary = output.lines().next().unwrap_or("完成").to_owned();
                            shell.git.feedback = Some(format!("git {label} 完成：{summary}"));
                        }
                        Err(err) => {
                            shell.show_error_notification(format!("git {label} 失败：{err}"))
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            self.refresh_remote_git(cx);
            cx.notify();
            return;
        }
        // git pull/push 等可能访问网络，必须在后台线程执行，避免阻塞 UI 线程导致界面无响应
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let label = args.join(" ");
        let root_bg = root.clone();
        let task = cx.background_executor().spawn(async move {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            openstark_git::git_cli(&root_bg, &refs)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                match result {
                    Ok(output) => {
                        let summary = output.lines().next().unwrap_or("完成").to_owned();
                        shell.git.feedback = Some(format!("git {label} 完成：{summary}"));
                    }
                    Err(err) => shell.show_error_notification(format!("git {label} 失败：{err}")),
                }
                shell.refresh_git(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// 合并选定分支进当前分支。
    pub(super) fn git_merge_branch_action(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if let Some(session) = self.remote.session.clone() {
            let handle = session.workspace.handle.clone();
            let root_text = root.to_string_lossy().into_owned();
            let name_bg = name.clone();
            let task = cx.background_executor().spawn(async move {
                handle.call(
                    "git_merge",
                    serde_json::json!({"root": root_text, "name": name_bg}),
                )
            });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |shell, cx| {
                    match result {
                        Ok(_) => shell.git.feedback = Some(format!("已合并 {name}")),
                        Err(err) => shell.show_error_notification(format!("合并失败：{err}")),
                    }
                    cx.notify();
                });
            })
            .detach();
            self.git.branch_popover = false;
            self.refresh_remote_git(cx);
            cx.notify();
            return;
        }
        match openstark_git::merge_branch(&root, &name) {
            Ok(conflicts) if conflicts.is_empty() => {
                self.git.feedback = Some(format!("已合并 {name}"));
            }
            Ok(conflicts) => {
                self.git.feedback = Some(format!(
                    "合并 {name} 有 {} 个冲突：{}",
                    conflicts.len(),
                    conflicts
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            Err(err) => self.show_error_notification(format!("合并失败：{err}")),
        }
        self.git.branch_popover = false;
        self.refresh_git(cx);
        cx.notify();
    }

    /// Git 列表滚动容器：悬停侧栏时在面板内边距处显示自定义滚动条，不遮挡行内操作按钮。
    pub(super) fn git_list_scrollbar(&self, content: impl IntoElement) -> impl IntoElement {
        let p = self.palette();
        let side_hovered = self.side_hovered;
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(content)
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .w(px(8.))
                    .child(
                        gpui_component::scroll::Scrollbar::vertical(&self.git_scroll)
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
                                        thumb.width(px(6.)).radius(px(3.)).inset(px(1.)).bg(p.fg2)
                                    })
                            }),
                    ),
            )
    }

    /// 根层分支选择弹框（VS Code 快速选择风格）：搜索 + 动作 + 最近/本地/远程/标签分组。
    pub(super) fn render_branch_popup(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if !self.git.branch_popover {
            return div().into_any_element();
        }
        let Some(anchor) = self.git_branch_anchor.get() else {
            return div().into_any_element();
        };
        let window_width = f32::from(window.viewport_size().width);
        let width = 392f32;
        let left = f32::from(anchor.left())
            .min((window_width - width - 8.).max(8.))
            .max(8.);
        let top = f32::from(anchor.bottom()) + 4.;
        let query = self.git_branch_filter.read(cx).value().to_lowercase();
        let matches = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);

        let mut list: gpui::Div = div().flex().flex_col().gap(px(1.));

        // 顶部搜索框 + 刷新 / 设置图标
        let search_row = h_flex()
            .items_center()
            .gap(px(6.))
            .pb(px(4.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w(px(0.))
                    .items_center()
                    .gap(px(6.))
                    .h(px(26.))
                    .px(px(8.))
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        Icon::new(IconName::Search)
                            .with_size(px(14.))
                            .text_color(p.fg_muted),
                    )
                    .child(
                        Input::new(&self.git_branch_filter)
                            .appearance(false)
                            .flex_1()
                            .min_w(px(0.))
                            .px(px(0.)),
                    ),
            )
            .child(
                div()
                    .id("branch-popup-refresh")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_color(p.fg_muted)
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .tooltip(|window, cx| Tooltip::new("刷新").build(window, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_git(cx);
                        cx.notify();
                    }))
                    .child(Icon::new(IconName::RefreshCw).with_size(px(15.))),
            )
            .child(
                div()
                    .id("branch-popup-settings")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_color(p.fg_muted)
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .tooltip(|window, cx| Tooltip::new("分支设置").build(window, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_toast("分支设置暂不可用");
                        cx.notify();
                    }))
                    .child(Icon::new(IconName::Settings2).with_size(px(15.))),
            );
        list = list.child(search_row);

        let mut any = false;
        // 顶部动作项
        let actions: Vec<(&'static str, IconName, &'static str, &'static str)> = vec![
            ("update", IconName::RefreshCw, "更新项目...", "Ctrl+T"),
            ("commit", IconName::CircleCheck, "提交...", "Ctrl+K"),
            ("push", IconName::ArrowUp, "推送...", "Ctrl+Shift+K"),
            ("newbranch", IconName::Plus, "新建分支...", "Ctrl+Alt+N"),
            ("checkout-ref", IconName::Tag, "签出标记或修订...", ""),
            ("stash", IconName::Inbox, "Stash 当前变更...", ""),
        ];
        for (index, (id, icon, label, key)) in actions.into_iter().enumerate() {
            if !matches(label) && !matches(key) {
                continue;
            }
            any = true;
            let action_id = id.to_owned();
            list = list.child(
                div()
                    .id(SharedString::from(format!("branch-action-{index}")))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_size(ui_px(12.))
                    .text_color(p.fg)
                    .hover(move |style| style.bg(p.hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.branch_popup_action(&action_id, window, cx);
                    }))
                    .child(Icon::new(icon).with_size(px(15.)).text_color(p.fg_muted))
                    .child(div().flex_1().child(label))
                    .when(!key.is_empty(), |this| {
                        this.child(
                            div()
                                .text_size(ui_px(11.))
                                .text_color(p.fg_muted)
                                .font_family("monospace")
                                .child(key),
                        )
                    }),
            );
            if id == "push" {
                list = list.child(div().h(px(1.)).bg(p.border).my(px(3.)));
            }
        }

        // 分组：最近 / 本地 / 远程（按远端目录分组）/ 标签
        let collapsed = &self.git.branch_collapsed;
        let recent: Vec<openstark_git::BranchInfo> = self
            .git
            .branch_recent
            .iter()
            .filter_map(|name| {
                self.git
                    .branches
                    .iter()
                    .find(|b| !b.remote && !b.tag && &b.name == name)
                    .cloned()
            })
            .filter(|b| matches(&b.name))
            .collect();
        let local: Vec<openstark_git::BranchInfo> = self
            .git
            .branches
            .iter()
            .filter(|b| !b.remote && !b.tag && matches(&b.name))
            .cloned()
            .collect();
        let remote_names: Vec<String> = {
            let mut remotes: Vec<String> = Vec::new();
            for b in self.git.branches.iter().filter(|b| b.remote && !b.tag) {
                if let Some((remote, branch)) = b.name.split_once('/')
                    && (matches(branch) || matches(&b.name))
                {
                    let key = format!("remote:{remote}");
                    if !remotes.contains(&key) {
                        remotes.push(key);
                    }
                }
            }
            remotes
        };
        let tags: Vec<openstark_git::BranchInfo> = self
            .git
            .branches
            .iter()
            .filter(|b| b.tag && matches(&b.name))
            .cloned()
            .collect();

        let add_group = |list: &mut gpui::Div,
                         key: String,
                         label: String,
                         rows: Vec<openstark_git::BranchInfo>| {
            let open = !collapsed.contains(&key);
            let toggle_key = key.clone();
            let mut group = div().flex().flex_col().child(
                div()
                    .id(SharedString::from(format!("branch-group-{key}")))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_size(ui_px(11.))
                    .text_color(p.fg_muted)
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.git.branch_collapsed.remove(&toggle_key) {
                            this.git.branch_collapsed.insert(toggle_key.clone());
                        }
                        cx.notify();
                    }))
                    .child(
                        Icon::new(if open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .with_size(px(12.)),
                    )
                    .child(label),
            );
            if open {
                for branch in rows {
                    let name = branch.name.clone();
                    let is_head = branch.is_head;
                    let remote = branch.remote;
                    let tag = branch.tag;
                    let upstream = branch.upstream.clone();
                    let display_name = if let Some((remote_name, short)) = name.split_once('/')
                        && remote_name.char_indices().next().is_some()
                        && !is_head
                    {
                        short.to_owned()
                    } else {
                        name.clone()
                    };
                    let icon = if is_head {
                        IconName::StarFill
                    } else if tag {
                        IconName::Tag
                    } else {
                        IconName::GitBranch
                    };
                    let menu_anchor = self.git_branch_menu_anchor.clone();
                    let menu_name = name.clone();
                    let id_name = name.clone();
                    let menu_remote = if remote {
                        name.split_once('/').map(|(r, _)| r.to_owned())
                    } else {
                        None
                    };
                    let row = div()
                        .id(SharedString::from(format!("branch-row-{key}-{id_name}")))
                        .flex()
                        .items_center()
                        .rounded(px(5.))
                        .hover(move |style| style.bg(p.hover))
                        .child(
                            div()
                                .id(SharedString::from(format!("branch-item-{key}-{id_name}")))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .flex_1()
                                .min_w(px(0.))
                                .h(px(28.))
                                .px(px(8.))
                                .cursor_pointer()
                                .text_size(ui_px(12.))
                                .text_color(p.fg)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.git.branch_popover = false;
                                    this.git.branch_menu = None;
                                    if tag {
                                        this.checkout_branch_action(name.clone(), cx);
                                        return;
                                    }
                                    let target_clone = name.clone();
                                    this.git.branch_recent.retain(|item| item != &target_clone);
                                    this.git.branch_recent.insert(0, target_clone.clone());
                                    this.git.branch_recent.truncate(5);
                                    this.checkout_branch_action(target_clone, cx);
                                }))
                                .child(Icon::new(icon).with_size(px(14.)).text_color(if is_head {
                                    p.accent_text
                                } else {
                                    p.fg_muted
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(display_name),
                                )
                                .when_some(upstream, |this, upstream| {
                                    this.child(
                                        div()
                                            .flex_none()
                                            .text_size(ui_px(11.))
                                            .text_color(p.fg_muted)
                                            .child(upstream),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("branch-arrow-{key}-{id_name}")))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(22.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_color(p.fg_muted)
                                .opacity(0.35)
                                .hover(move |style| style.opacity(1.).bg(p.hover).text_color(p.fg))
                                .on_prepaint(move |bounds, _, _| menu_anchor.set(Some(bounds)))
                                .on_click(cx.listener({
                                    let menu_name = menu_name.clone();
                                    let menu_remote = menu_remote.clone();
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.git.branch_menu =
                                            Some((menu_name.clone(), is_head, menu_remote.clone()));
                                        cx.notify();
                                    }
                                }))
                                .child(Icon::new(IconName::ChevronRight).with_size(px(13.))),
                        );
                    group = group.child(row);
                }
            }
            *list = std::mem::replace(list, div()).child(group);
        };

        if !recent.is_empty() && (matches("最近") || !query.is_empty()) {
            any = true;
            add_group(&mut list, "recent".into(), "最近".into(), recent);
        }
        if !local.is_empty() && (matches("本地") || !query.is_empty()) {
            any = true;
            add_group(&mut list, "local".into(), "本地".into(), local);
        }
        // 远程：先渲染“远程”分组，再按远端目录分组
        if !remote_names.is_empty() && (matches("远程") || !query.is_empty()) {
            any = true;
            let remote_open = !collapsed.contains("remote");
            let toggle = "remote".to_owned();
            let mut remote_group = div().flex().flex_col().child(
                div()
                    .id("branch-group-remote")
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_size(ui_px(11.))
                    .text_color(p.fg_muted)
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.git.branch_collapsed.remove(&toggle) {
                            this.git.branch_collapsed.insert(toggle.clone());
                        }
                        cx.notify();
                    }))
                    .child(
                        Icon::new(if remote_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .with_size(px(12.)),
                    )
                    .child("远程"),
            );
            if remote_open {
                for key in remote_names {
                    let remote_name = key.strip_prefix("remote:").unwrap_or(&key).to_owned();
                    let remote_label = remote_name.clone();
                    let rows: Vec<openstark_git::BranchInfo> = self
                        .git
                        .branches
                        .iter()
                        .filter(|b| {
                            b.remote
                                && !b.tag
                                && b.name.split_once('/').is_some_and(|(r, branch)| {
                                    r == remote_name && (matches(branch) || matches(&b.name))
                                })
                        })
                        .cloned()
                        .collect();
                    if rows.is_empty() {
                        continue;
                    }
                    let dir_open = !collapsed.contains(&key);
                    let dir_toggle = key.clone();
                    let mut dir_group = div().flex().flex_col().pl(px(12.)).child(
                        div()
                            .id(SharedString::from(format!("branch-remote-{remote_name}")))
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .text_size(ui_px(12.))
                            .text_color(p.fg)
                            .hover(move |style| style.bg(p.hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.git.branch_collapsed.remove(&dir_toggle) {
                                    this.git.branch_collapsed.insert(dir_toggle.clone());
                                }
                                cx.notify();
                            }))
                            .child(
                                Icon::new(if dir_open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .with_size(px(12.))
                                .text_color(p.fg_muted),
                            )
                            .child(
                                Icon::new(IconName::Folder)
                                    .with_size(px(14.))
                                    .text_color(p.fg_muted),
                            )
                            .child(remote_label),
                    );
                    if dir_open {
                        for branch in rows {
                            let branch_name = branch
                                .name
                                .split_once('/')
                                .map(|(_, b)| b.to_owned())
                                .unwrap_or_else(|| branch.name.clone());
                            let full_name = branch.name.clone();
                            let is_head = branch.is_head;
                            let menu_anchor = self.git_branch_menu_anchor.clone();
                            let menu_name = full_name.clone();
                            let id_full = full_name.clone();
                            let remote_for_menu = remote_name.clone();
                            dir_group = dir_group.child(
                                div()
                                    .id(SharedString::from(format!("branch-row-{key}-{id_full}")))
                                    .flex()
                                    .items_center()
                                    .rounded(px(5.))
                                    .hover(move |style| style.bg(p.hover))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "branch-item-{key}-{id_full}"
                                            )))
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .flex_1()
                                            .min_w(px(0.))
                                            .h(px(28.))
                                            .px(px(8.))
                                            .cursor_pointer()
                                            .text_size(ui_px(12.))
                                            .text_color(p.fg)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.git.branch_popover = false;
                                                this.git.branch_menu = None;
                                                this.checkout_branch_action(full_name.clone(), cx);
                                            }))
                                            .child(
                                                Icon::new(if is_head {
                                                    IconName::StarFill
                                                } else {
                                                    IconName::GitBranch
                                                })
                                                .with_size(px(14.))
                                                .text_color(if is_head {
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
                                                    .child(branch_name),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "branch-arrow-{key}-{id_full}"
                                            )))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .size(px(22.))
                                            .rounded(px(4.))
                                            .cursor_pointer()
                                            .text_color(p.fg_muted)
                                            .opacity(0.35)
                                            .hover(move |style| {
                                                style.opacity(1.).bg(p.hover).text_color(p.fg)
                                            })
                                            .on_prepaint(move |bounds, _, _| {
                                                menu_anchor.set(Some(bounds))
                                            })
                                            .on_click(cx.listener({
                                                let menu_name = menu_name.clone();
                                                let remote_for_menu = remote_for_menu.clone();
                                                move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.git.branch_menu = Some((
                                                        menu_name.clone(),
                                                        is_head,
                                                        Some(remote_for_menu.clone()),
                                                    ));
                                                    cx.notify();
                                                }
                                            }))
                                            .child(
                                                Icon::new(IconName::ChevronRight)
                                                    .with_size(px(13.)),
                                            ),
                                    ),
                            );
                        }
                    }
                    remote_group = remote_group.child(dir_group);
                }
            }
            list = list.child(remote_group);
        }
        if !tags.is_empty() && (matches("标签") || !query.is_empty()) {
            any = true;
            add_group(&mut list, "tags".into(), "标签".into(), tags);
        }

        if !any {
            list = list.child(
                div()
                    .py(px(16.))
                    .text_center()
                    .text_size(ui_px(12.))
                    .text_color(p.fg_muted)
                    .child("没有匹配的分支或操作"),
            );
        }

        let pop = div()
            .id("branch-popup")
            .absolute()
            .top(px(top))
            .left(px(left))
            .w(px(width))
            .max_h(px(560.))
            .overflow_y_scroll()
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
            .child(list);

        // 分支行右侧操作子菜单（根层定位在箭头右侧）
        let mut menu_el: gpui::AnyElement = div().into_any_element();
        if let Some((branch, is_head, remote)) = self.git.branch_menu.clone() {
            let base = self.git.branch.clone();
            let label = branch.clone();
            let short = remote
                .as_deref()
                .and_then(|r| label.strip_prefix(&format!("{r}/")))
                .unwrap_or(&label)
                .to_owned();
            let items: Vec<(&'static str, String, bool, bool)> = vec![
                ("checkout", "签出".into(), true, false),
                (
                    "new-from",
                    format!("从 '{label}' 新建分支..."),
                    false,
                    false,
                ),
                (
                    "checkout-rebase",
                    format!("签出并变基到 '{base}'"),
                    false,
                    false,
                ),
                ("compare", format!("与 '{base}' 比较"), false, false),
                ("worktree-diff", "显示与工作树的差异".into(), false, false),
                (
                    "rebase-base-to",
                    format!("将 '{base}' 变基到 '{label}'"),
                    false,
                    false,
                ),
                (
                    "merge-into-base",
                    format!("将 '{label}' 合并到 '{base}' 中"),
                    false,
                    false,
                ),
                (
                    "new-worktree",
                    format!("来自 '{label}' 的新工作树..."),
                    false,
                    false,
                ),
                (
                    "pull-rebase",
                    format!("使用“变基”拉入 '{base}'"),
                    false,
                    false,
                ),
                (
                    "pull-merge",
                    format!("使用“合并”拉入 '{base}'"),
                    false,
                    false,
                ),
                ("delete", "删除".into(), false, true),
            ];
            let anchor = self.git_branch_menu_anchor.get();
            if let Some(anchor) = anchor {
                let window_width = f32::from(window.viewport_size().width);
                let menu_width = 240f32;
                let mut left = f32::from(anchor.right()) + 4.;
                if left + menu_width > window_width - 8. {
                    left = (f32::from(anchor.left()) - menu_width - 4.).max(8.);
                }
                let top = f32::from(anchor.top()).max(8.);
                let mut menu = div()
                    .id("branch-submenu")
                    .absolute()
                    .top(px(top))
                    .left(px(left))
                    .w(px(menu_width))
                    .p(px(5.))
                    .rounded(px(7.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                for (index, (id, label, selected, danger)) in items.into_iter().enumerate() {
                    if matches!(
                        id,
                        "new-from" | "new-worktree" | "pull-rebase" | "pull-merge"
                    ) {
                        // 分组分隔：在比较类动作和拉入动作前留分隔
                        if matches!(id, "new-from" | "pull-rebase") {
                            menu = menu.child(div().h(px(1.)).bg(p.border).my(px(3.)));
                        }
                    }
                    let action_id = id.to_owned();
                    let target = short.clone();
                    let remote_bg = remote.clone();
                    menu = menu.child(
                        div()
                            .id(SharedString::from(format!("branch-menu-{index}")))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .h(px(27.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .text_size(ui_px(12.))
                            .whitespace_nowrap()
                            .when(selected, |this| {
                                this.bg(p.tint).text_color(if danger {
                                    p.danger
                                } else {
                                    p.accent_text
                                })
                            })
                            .text_color(if danger { p.danger } else { p.fg })
                            .hover(move |style| style.bg(p.hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let id = action_id.clone();
                                this.git.branch_menu = None;
                                this.branch_submenu_action(
                                    &id,
                                    &target,
                                    is_head,
                                    remote_bg.as_deref(),
                                    window,
                                    cx,
                                );
                            }))
                            .child(label),
                    );
                }
                menu_el = menu.into_any_element();
            }
        }
        div()
            .id("branch-popup-backdrop")
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("branch-popup-dismiss")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.git.branch_popover = false;
                            this.git.branch_menu = None;
                            cx.notify();
                        }),
                    ),
            )
            .child(pop)
            .child(menu_el)
            .into_any_element()
    }

    /// 分支弹框顶部动作（更新 / 提交 / 推送 / 新建分支 / 签出标记或修订）。
    pub(super) fn branch_popup_action(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.git.branch_popover = false;
        self.git.branch_menu = None;
        match id {
            "update" => {
                self.confirm_choice = false;
                self.confirm = Some(ConfirmRequest {
                    title: "更新项目",
                    message: format!(
                        "将从远程拉取更新到当前分支 “{}”。请选择整合方式：",
                        self.git.branch
                    ),
                    action: ConfirmAction::GitCommand(vec!["pull".into(), "--no-rebase".into()]),
                    alternate: Some((
                        "变基（rebase）",
                        ConfirmAction::GitCommand(vec!["pull".into(), "--rebase".into()]),
                    )),
                    choose: true,
                });
            }
            "commit" => self.open_git_commit(cx),
            "push" => {
                self.confirm = Some(ConfirmRequest::new(
                    "推送",
                    format!("将把当前分支 “{}” 的提交推送到远程。", self.git.branch),
                    ConfirmAction::GitCommand(vec!["push".into()]),
                ));
            }
            "newbranch" => self.prompt_new_branch(window, cx),
            "checkout-ref" => {
                self.open_prompt(
                    "签出标记或修订",
                    "分支名 / 标签 / 提交哈希",
                    "",
                    PromptAction::CheckoutRef,
                    window,
                    cx,
                );
            }
            "stash" => self.stash_save_action(cx),
            _ => {}
        }
        cx.notify();
    }

    /// 分支行右侧子菜单动作。
    pub(super) fn branch_submenu_action(
        &mut self,
        id: &str,
        target: &str,
        is_head: bool,
        remote: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let full = match remote {
            Some(r) if !target.contains('/') => format!("{r}/{target}"),
            _ => target.to_owned(),
        };
        self.git.branch_popover = false;
        match id {
            "checkout" => {
                if !is_head {
                    self.git.branch_recent.retain(|item| item != target);
                    self.git.branch_recent.insert(0, target.to_owned());
                    self.git.branch_recent.truncate(5);
                }
                self.checkout_branch_action(full, cx);
            }
            "new-from" => {
                self.open_prompt(
                    "新建分支",
                    "分支名，如 feature/login",
                    "",
                    PromptAction::NewBranchFrom(full),
                    window,
                    cx,
                );
            }
            "checkout-rebase" => {
                let branch = self.git.branch.clone();
                self.confirm = Some(ConfirmRequest::new(
                    "签出并变基",
                    format!("将对 “{full}” 执行变基并签出到该分支。"),
                    ConfirmAction::GitCommand(vec!["rebase".into(), branch]),
                ));
            }
            "compare" => {
                let base = self.git.branch.clone();
                self.git_cli_action(&["diff", "--stat", &format!("{base}...{full}")], cx);
            }
            "worktree-diff" => {
                self.git_cli_action(&["diff", "--stat", &full], cx);
            }
            "rebase-base-to" => {
                self.open_rebase_dialog(&full, cx);
            }
            "merge-into-base" => {
                self.confirm = Some(ConfirmRequest {
                    title: "合并分支",
                    message: format!("将把 “{full}” 合并到当前分支 “{}”。", self.git.branch),
                    action: ConfirmAction::MergeBranch(full),
                    alternate: None,
                    choose: false,
                });
                self.git.branch_popover = false;
            }
            "new-worktree" => {
                self.show_toast("工作树暂不支持");
            }
            "pull-rebase" => {
                self.confirm = Some(ConfirmRequest::new(
                    "拉入并变基",
                    format!(
                        "将从远程拉取 “{full}” 并以变基方式整合到当前分支 “{}”。",
                        self.git.branch
                    ),
                    ConfirmAction::GitCommand(vec!["pull".into(), "--rebase".into(), full]),
                ));
            }
            "pull-merge" => {
                self.confirm = Some(ConfirmRequest::new(
                    "拉入并合并",
                    format!(
                        "将从远程拉取 “{full}” 并以合并方式整合到当前分支 “{}”。",
                        self.git.branch
                    ),
                    ConfirmAction::GitCommand(vec!["pull".into(), "--no-rebase".into(), full]),
                ));
            }
            "delete" => self.delete_branch_action(full, cx),
            _ => {}
        }
        cx.notify();
    }

    /// 删除分支：当前分支给出提示，其它分支先确认再执行 `git branch -D`。
    pub(super) fn delete_branch_action(&mut self, name: String, cx: &mut Context<Self>) {
        if name == self.git.branch {
            self.show_toast("不能删除当前分支");
            cx.notify();
            return;
        }
        self.confirm = Some(ConfirmRequest {
            title: "删除分支",
            message: format!("将删除分支 “{name}”，此操作不可撤销。"),
            action: ConfirmAction::DeleteBranch(name),
            alternate: None,
            choose: false,
        });
        cx.notify();
    }

    pub(super) fn render_git_panel(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(root) = self.git.root.clone() else {
            return div()
                .p(px(16.))
                .text_color(p.fg_muted)
                .child("请先打开文件夹")
                .into_any_element();
        };
        let _ = root;
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .px(px(4.))
            .pt(px(4.))
            .pb(px(8.))
            .gap(px(6.));

        // 分支选择器：带底色与描边，点击在根层弹出 VS Code 风格分支/操作弹框
        let branch_label = if self.git.branch.is_empty() {
            "HEAD".to_owned()
        } else {
            self.git.branch.clone()
        };
        let branch_anchor = self.git_branch_anchor.clone();
        panel = panel.child(
            div()
                .id("git-branch-button")
                .flex()
                .items_center()
                .gap(px(4.))
                .flex_1()
                .min_w(px(0.))
                .h(px(32.))
                .px(px(8.))
                .rounded(px(5.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .text_size(ui_px(13.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .text_color(p.fg2)
                .hover(move |style| style.border_color(p.border_strong).text_color(p.fg))
                .on_prepaint(move |bounds, _, _| branch_anchor.set(Some(bounds)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.git.branch_popover = !this.git.branch_popover;
                    if this.git.branch_popover {
                        this.git.branch_menu = None;
                        this.git_branch_filter.update(cx, |state, cx| {
                            state.set_value("", window, cx);
                        });
                    }
                    cx.notify();
                }))
                .child(
                    Icon::new(IconName::GitBranch)
                        .with_size(px(14.))
                        .text_color(p.accent_text),
                )
                .child(div().flex_1().child(branch_label))
                .child(Icon::new(IconName::ChevronDown).with_size(px(12.))),
        );

        let changes = self.git.changes.clone();
        let checked_count = self.git.checked.len();
        let tracked_paths: Vec<String> = changes
            .iter()
            .filter(|change| !change.is_untracked())
            .map(|change| change.path.to_string_lossy().replace('\\', "/"))
            .collect();
        let tracked_count = tracked_paths.len();
        let tracked_checked = !tracked_paths.is_empty()
            && tracked_paths
                .iter()
                .all(|path| self.git.checked.contains(path));
        let untracked_count = changes
            .iter()
            .filter(|change| change.is_untracked())
            .count();

        let metrics = GitTreeMetrics {
            indent: self.settings.appearance.explorer_indent.clamp(8.0, 28.0),
            row_height: self
                .settings
                .appearance
                .explorer_row_height
                .clamp(20.0, 36.0),
        };
        let checkbox = |id: &'static str, checked: bool, p: Palette| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .flex_none()
                .size(px(14.))
                .rounded(px(4.))
                .border_1()
                .border_color(if checked { p.accent } else { p.border_strong })
                .bg(if checked { p.accent } else { p.surface })
                .text_size(ui_px(10.))
                .text_color(gpui::white())
                .when(checked, |this| this.child("✓"))
        };
        // 分组标题行：展开/收起箭头（与资源管理器文件夹行一致）+ 可选多选框 + 标题 + 数量
        let section_header = |id: &'static str,
                              title: &'static str,
                              count: usize,
                              collapsed: bool,
                              toggle: Option<gpui::AnyElement>,
                              p: Palette| {
            h_flex()
                .id(id)
                .items_center()
                .gap(px(4.))
                .w_full()
                .pl(px(4.))
                .pr(px(6.))
                .h(px(metrics.row_height))
                .min_h(px(metrics.row_height))
                .max_h(px(metrics.row_height))
                .flex_shrink_0()
                .rounded(px(5.))
                .cursor_pointer()
                .hover(move |style| style.bg(p.hover))
                .text_size(ui_px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg)
                .child(
                    Icon::new(if collapsed {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    })
                    .with_size(px(13.))
                    .text_color(p.fg_muted),
                )
                .when_some(toggle, |this, toggle| this.child(toggle))
                .child(div().flex_1().min_w(px(0.)).child(title))
                .child(
                    div()
                        .flex_none()
                        .min_w(px(18.))
                        .h(px(16.))
                        .px(px(5.))
                        .rounded(px(5.))
                        .bg(p.surface2)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(ui_px(11.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(p.fg_muted)
                        .child(count.to_string()),
                )
        };

        let mut list = div()
            .id("git-changes")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .scrollbar_width(px(0.))
            .track_scroll(&self.git_scroll)
            .rounded(px(7.))
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .py(px(4.))
            .pl(px(2.))
            .pr(px(8.))
            .gap(px(0.));
        if tracked_count > 0 {
            let tracked_collapsed = self.git.tracked_collapsed;
            let toggle = checkbox("git-check-all", tracked_checked, p)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    let paths: Vec<String> = this
                        .git
                        .changes
                        .iter()
                        .filter(|change| !change.is_untracked())
                        .map(|change| change.path.to_string_lossy().replace(['\\', '/'], "/"))
                        .collect();
                    let all_checked = !paths.is_empty()
                        && paths.iter().all(|path| this.git.checked.contains(path));
                    if all_checked {
                        for path in &paths {
                            this.git.checked.remove(path);
                        }
                    } else {
                        for path in &paths {
                            this.git.checked.insert(path.clone());
                        }
                    }
                    cx.notify();
                }))
                .into_any_element();
            list = list.child(
                section_header(
                    "git-section-tracked",
                    "未提交",
                    tracked_count,
                    tracked_collapsed,
                    Some(toggle),
                    p,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.git.tracked_collapsed = !this.git.tracked_collapsed;
                    cx.notify();
                })),
            );
            if !tracked_collapsed {
                for element in git_change_tree_elements(
                    &self.git,
                    &changes,
                    |change| !change.is_untracked(),
                    0,
                    metrics,
                    p,
                    cx,
                ) {
                    list = list.child(element);
                }
            }
        }
        if untracked_count > 0 {
            let untracked_collapsed = self.git.untracked_collapsed;
            if tracked_count > 0 && !self.git.tracked_collapsed {
                list = list.child(div().h(px(1.)).bg(p.border).my(px(3.)).into_any_element());
            }
            list = list.child(
                section_header(
                    "git-section-untracked",
                    "未管理",
                    untracked_count,
                    untracked_collapsed,
                    None,
                    p,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.git.untracked_collapsed = !this.git.untracked_collapsed;
                    cx.notify();
                })),
            );
            if !untracked_collapsed {
                for element in git_change_tree_elements(
                    &self.git,
                    &changes,
                    |change| change.is_untracked(),
                    0,
                    metrics,
                    p,
                    cx,
                ) {
                    list = list.child(element);
                }
            }
        }
        if changes.is_empty() {
            list = list.child(
                div()
                    .px(px(8.))
                    .py(px(6.))
                    .text_size(ui_px(11.))
                    .text_color(p.fg_muted)
                    .child("没有本地更改"),
            );
        }
        panel = panel.child(self.git_list_scrollbar(list));

        // 提交信息区固定在底部（不随文件列表滚动）
        let mut footer = div().flex().flex_col().flex_none().gap(px(8.)).pt(px(4.));
        if !self.commit_suggestions.is_empty() {
            let mut suggestions = div()
                .id("git-commit-suggestions")
                .flex()
                .flex_col()
                .max_h(px(140.))
                .overflow_y_scroll()
                .rounded(px(5.))
                .border_1()
                .border_color(p.border)
                .bg(p.surface);
            for (index, candidate) in self.commit_suggestions.clone().into_iter().enumerate() {
                let candidate_click = candidate.clone();
                suggestions = suggestions.child(
                    div()
                        .id(("git-commit-suggestion", index))
                        .px(px(8.))
                        .py(px(5.))
                        .text_size(ui_px(11.))
                        .cursor_pointer()
                        .hover(move |style| style.bg(p.hover))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.apply_commit_suggestion(candidate_click.clone(), window, cx);
                        }))
                        .child(candidate),
                );
            }
            footer = footer.child(suggestions);
        }
        footer = footer.child(
            div()
                .rounded(px(7.))
                .border_1()
                .border_color(p.border)
                .bg(p.surface)
                .p(px(8.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .h(px(84.))
                        .w_full()
                        .rounded(px(5.))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.bg)
                        .overflow_hidden()
                        .child(Textarea::new(&self.git_sidebar_message).size_full()),
                )
                .child(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .child(
                            div()
                                .id("git-commit-button")
                                .flex()
                                .items_center()
                                .justify_center()
                                .h(px(28.))
                                .px(px(12.))
                                .rounded(px(5.))
                                .bg(p.accent)
                                .text_color(gpui::white())
                                .text_size(ui_px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .cursor_pointer()
                                .hover(move |style| style.opacity(0.9))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.git_commit_action(window, cx)
                                }))
                                .child("提交"),
                        )
                        .child(div().flex_1())
                        .when(checked_count > 0, |this| {
                            this.child(
                                div()
                                    .flex_none()
                                    .text_size(ui_px(11.))
                                    .text_color(p.fg_muted)
                                    .child(format!("已选 {checked_count}")),
                            )
                        }),
                ),
        );
        panel = panel.child(footer);
        panel.into_any_element()
    }

    pub(super) fn render_git_commit(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if !self.git.loaded {
            self.refresh_git(cx);
        }
        let toolbar = self.render_git_diff_toolbar(p, cx).into_any_element();
        if self.git.selected_tab == 1 {
            return div()
                .flex()
                .flex_col()
                .size_full()
                .bg(p.bg)
                .text_color(p.fg)
                .child(toolbar)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .p(px(12.))
                        .child(self.render_git_log_view(p, cx)),
                )
                .into_any_element();
        }
        // 变更视图：IDEA 风格整页并排差异（旧版本 | 当前版本）
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(p.bg)
            .text_color(p.fg)
            .child(toolbar)
            .child(self.render_git_diff_pane(p, cx))
            .into_any_element()
    }

    /// 变更页顶部工具栏：上一个 / 下一个差异、打开文件、文件切换、折叠全部、统计、视图切换与「更多」菜单。
    pub(super) fn render_git_diff_toolbar(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let detailed = self.git.selected_tab == 0;
        let change_count = self.git_diff_view.change_count;
        let can_nav = detailed && change_count > 0;
        let mut step_cursor = self.git.diff_change_cursor;
        if change_count > 0 {
            step_cursor %= change_count;
        }
        let selected_index = self.git.selected_file.as_ref().and_then(|file| {
            self.git
                .changes
                .iter()
                .position(|change| change.path.to_string_lossy().replace(['\\', '/'], "/") == *file)
        });
        let total = self.git.changes.len();
        let label = if detailed {
            match selected_index {
                Some(index) => format!("{}/{} 个文件", index + 1, total),
                None if total > 0 => format!("{}/{} 个文件", 1, total),
                None => "0/0 个文件".to_owned(),
            }
        } else {
            format!("日志 · {} 个提交", self.git.log.len())
        };
        let all_expanded = self.git.diff_expand_all;
        let mut bar = h_flex()
            .items_center()
            .gap(px(2.))
            .h(px(32.))
            .px(px(8.))
            .flex_none()
            .border_b_1()
            .border_color(p.border)
            .bg(p.bg)
            .text_size(ui_px(12.));
        let _ = step_cursor;
        let prev_enabled = can_nav;
        let next_enabled = can_nav;
        bar = bar
            .child(
                diff_toolbar_button("diff-prev", p)
                    .when(prev_enabled, |this| {
                        this.cursor_pointer()
                            .text_color(p.fg2)
                            .hover(move |style| style.bg(p.hover))
                    })
                    .when(!prev_enabled, |this| {
                        this.text_color(p.fg_muted.opacity(0.4))
                    })
                    .tooltip(|window, cx| Tooltip::new("上一个差异").build(window, cx))
                    .when(prev_enabled, |this| {
                        this.on_click(cx.listener(|this, _, _, cx| this.git_diff_step(false, cx)))
                    })
                    .child(Icon::new(IconName::ArrowUp).with_size(px(14.))),
            )
            .child(
                diff_toolbar_button("diff-next", p)
                    .when(next_enabled, |this| {
                        this.cursor_pointer()
                            .text_color(p.fg2)
                            .hover(move |style| style.bg(p.hover))
                    })
                    .when(!next_enabled, |this| {
                        this.text_color(p.fg_muted.opacity(0.4))
                    })
                    .tooltip(|window, cx| Tooltip::new("下一个差异").build(window, cx))
                    .when(can_nav, |this| {
                        this.on_click(cx.listener(|this, _, _, cx| this.git_diff_step(true, cx)))
                    })
                    .child(Icon::new(IconName::ArrowDown).with_size(px(14.))),
            )
            .child(div().w(px(1.)).h(px(16.)).bg(p.border).mx(px(4.)));
        if detailed {
            let edit_enabled = selected_index.is_some();
            bar = bar
                .child(
                    diff_toolbar_button("diff-edit-source", p)
                        .when(edit_enabled, |this| {
                            this.cursor_pointer()
                                .text_color(p.fg2)
                                .hover(move |style| style.bg(p.hover))
                        })
                        .when(!edit_enabled, |this| {
                            this.text_color(p.fg_muted.opacity(0.4))
                        })
                        .tooltip(|window, cx| Tooltip::new("打开文件").build(window, cx))
                        .when(edit_enabled, |this| {
                            this.on_click(cx.listener(|this, _, window, cx| {
                                if let Some(file) = this.git.selected_file.clone() {
                                    this.context_menu = None;
                                    if this.remote.session.is_some() {
                                        this.open_remote_file(file, cx);
                                    } else {
                                        let root = this
                                            .git
                                            .repo_root
                                            .clone()
                                            .or_else(|| this.git.root.clone())
                                            .or_else(|| {
                                                this.workspace.root().map(Path::to_path_buf)
                                            });
                                        if let Some(root) = root {
                                            this.open_file(root.join(file), window, cx);
                                        }
                                    }
                                }
                            }))
                        })
                        .child(Icon::new(IconName::Pencil).with_size(px(14.))),
                )
                .child(div().w(px(1.)).h(px(16.)).bg(p.border).mx(px(4.)))
                .child(
                    diff_toolbar_button("diff-prev-file", p)
                        .when(total > 0, |this| {
                            this.cursor_pointer()
                                .text_color(p.fg2)
                                .hover(move |style| style.bg(p.hover))
                        })
                        .when(total == 0, |this| this.text_color(p.fg_muted.opacity(0.4)))
                        .when(total > 0, |this| {
                            this.on_click(cx.listener(|this, _, _, cx| {
                                this.git_diff_file_step(false, cx);
                            }))
                        })
                        .child(Icon::new(IconName::ArrowLeft).with_size(px(14.))),
                )
                .child(
                    div()
                        .flex_none()
                        .px(px(4.))
                        .text_size(ui_px(12.))
                        .text_color(p.accent_text)
                        .child(label),
                )
                .child(
                    diff_toolbar_button("diff-next-file", p)
                        .when(total > 0, |this| {
                            this.cursor_pointer()
                                .text_color(p.fg2)
                                .hover(move |style| style.bg(p.hover))
                        })
                        .when(total == 0, |this| this.text_color(p.fg_muted.opacity(0.4)))
                        .when(total > 0, |this| {
                            this.on_click(cx.listener(|this, _, _, cx| {
                                this.git_diff_file_step(true, cx);
                            }))
                        })
                        .child(Icon::new(IconName::ArrowRight).with_size(px(14.))),
                )
                .child(div().w(px(1.)).h(px(16.)).bg(p.border).mx(px(4.)))
                .child(
                    diff_toolbar_button("diff-expand-all", p)
                        .text_color(p.fg2)
                        .cursor_pointer()
                        .when(all_expanded, |this| this.bg(p.diff_mod_inline))
                        .hover(move |style| style.bg(p.hover))
                        .tooltip(|window, cx| {
                            Tooltip::new("展开/折叠所有未改动片段").build(window, cx)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.git.diff_expand_all = !all_expanded;
                            if !this.git.diff_expand_all {
                                this.git.diff_expanded.clear();
                            }
                            this.rebuild_git_diff_view();
                            cx.notify();
                        }))
                        .child(Icon::new(IconName::ChevronsUpDown).with_size(px(14.))),
                );
        }
        bar = bar.child(div().flex_1());
        if detailed {
            let changes = self.git_diff_view.change_count;
            let moved = self.git_diff_view.moved_count;
            let split = self.git.side_by_side;
            bar = bar
                .child(
                    div()
                        .flex_none()
                        .text_size(ui_px(11.))
                        .text_color(p.fg_muted)
                        .child(format!("{changes} 处差异 · 已移动 {moved} 个代码块")),
                )
                .child(
                    // 并排 / 统一视图切换：并排（左）选中为蓝底，统一（右）为描边方框
                    h_flex()
                        .items_center()
                        .h(px(24.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(p.border)
                        .overflow_hidden()
                        .child(
                            div()
                                .id("diff-mode-split")
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(24.))
                                .h_full()
                                .cursor_pointer()
                                .bg(if split {
                                    p.diff_mod_inline
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if split { p.fg } else { p.fg2 })
                                .hover(move |style| style.bg(p.hover))
                                .tooltip(|window, cx| Tooltip::new("并排视图").build(window, cx))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.git.side_by_side = true;
                                    cx.notify();
                                }))
                                .child(Icon::new(IconName::Columns2).with_size(px(14.))),
                        )
                        .child(div().w(px(1.)).h_full().bg(p.border))
                        .child(
                            div()
                                .id("diff-mode-unified")
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(24.))
                                .h_full()
                                .cursor_pointer()
                                .bg(if !split {
                                    p.diff_mod_inline
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if !split { p.fg } else { p.fg2 })
                                .hover(move |style| style.bg(p.hover))
                                .tooltip(|window, cx| Tooltip::new("统一视图").build(window, cx))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.git.side_by_side = false;
                                    cx.notify();
                                }))
                                .child(Icon::new(IconName::Square).with_size(px(13.))),
                        ),
                );
        }
        bar = bar.child(
            div()
                .id("diff-more")
                .flex()
                .items_center()
                .justify_center()
                .size(px(24.))
                .rounded(px(5.))
                .cursor_pointer()
                .text_color(if self.git.diff_menu_open {
                    p.fg
                } else {
                    p.fg_muted
                })
                .when(self.git.diff_menu_open, |this| {
                    this.bg(p.tint).text_color(p.accent_text)
                })
                .hover(move |style| style.bg(p.hover))
                .tooltip(|window, cx| Tooltip::new("更多").build(window, cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| cx.stop_propagation()),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.git.diff_menu_open = !this.git.diff_menu_open;
                    cx.notify();
                }))
                .child(Icon::new(IconName::EllipsisVertical).with_size(px(14.))),
        );
        let mut bar = bar.relative();
        if self.git.diff_menu_open {
            bar = bar.child(
                div()
                    .id("diff-more-menu")
                    .absolute()
                    .right(px(8.))
                    .top(px(30.))
                    .w(px(150.))
                    .p(px(5.))
                    .rounded(px(7.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        diff_menu_item("diff-menu-log", !detailed, p, "日志").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.git.selected_tab = usize::from(this.git.selected_tab == 0);
                                this.git.diff_menu_open = false;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        diff_menu_item(
                            "diff-menu-ignore-ws",
                            self.git.ignore_whitespace,
                            p,
                            "忽略空白差异",
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.git.ignore_whitespace = !this.git.ignore_whitespace;
                            this.git.diff_menu_open = false;
                            this.refresh_git(cx);
                            cx.notify();
                        })),
                    ),
            );
        }
        bar.into_any_element()
    }

    /// 变更页差异区域：IDEA 风格并排（旧版本 / 当前版本）或统一视图。
    pub(super) fn render_git_diff_pane(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let selected = self.git.selected_file.clone();
        let diff_owned = self.git.diff.clone();
        if selected.is_none() || diff_owned.is_none() {
            return div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(p.fg_muted)
                .text_size(ui_px(12.))
                .child("点击 Git 侧栏的更改文件查看差异")
                .into_any_element();
        }
        let diff = diff_owned.expect("checked");
        let view = self.git_diff_view.clone();
        let model = self.git_diff_model.clone().expect("checked");
        let mono: SharedString = editor_font_family_from_app(&self.settings, cx).into();
        let editor_size = ui_px(13.);
        let line_height = px(f32::from(editor_size) * 1.25);

        // 顶部信息行：左栏显示旧版本短哈希 + 文件路径，右栏起点居中显示「当前版本」勾选标签
        let head_id = diff.head_id.clone().unwrap_or_default();
        let path_text = diff.path.to_string_lossy().replace('\\', "/");
        let left_meta = div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .gap(px(8.))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(div().flex_none().text_color(p.fg_muted).child(head_id))
            .child(div().overflow_hidden().text_ellipsis().child(path_text));
        let right_meta = div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .justify_center()
            .when(self.git.side_by_side, |this| {
                this.child(
                    h_flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        .text_size(ui_px(11.))
                        .text_color(p.fg2)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(13.))
                                .rounded(px(3.))
                                .border_1()
                                .border_color(p.fg_muted.opacity(0.7))
                                .text_size(px(9.))
                                .text_color(p.fg2)
                                .child("✓"),
                        )
                        .child("当前版本"),
                )
            });
        let file_header = h_flex()
            .items_center()
            .h(px(22.))
            .px(px(10.))
            .flex_none()
            .text_size(ui_px(12.))
            .text_color(p.fg2)
            .child(left_meta)
            .when(self.git.side_by_side, |this| {
                this.child(div().flex_none().w(px(1.)).h(px(14.)).bg(p.border))
            })
            .child(right_meta);

        let split = self.git.side_by_side;
        let rows = if split {
            view.rows.len()
        } else {
            view.unified.len()
        };
        let pane = self.git_diff_view.clone();
        let model_for_rows = model.clone();
        let marks = model.overview_marks();
        let cx_entity = cx.entity();

        let column_header = div().h(px(1.)).flex_none().bg(p.border).into_any_element();

        let list = uniform_list("git-diff-rows", rows, move |range, _window, _app| {
            let pane = pane.clone();
            let model = model_for_rows.clone();
            let mono = mono.clone();
            let p = p;
            let shell = cx_entity.clone();
            range
                .map(|row_ix| {
                    render_git_diff_row(
                        row_ix,
                        split,
                        &pane,
                        &model,
                        &mono,
                        editor_size,
                        line_height,
                        p,
                        shell.clone(),
                    )
                })
                .collect()
        })
        .track_scroll(&self.git_diff_scroll)
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .px(px(0.));

        // 两侧变更概览条：按行比例显示修改 / 新增 / 删除块
        let overview_left = diff_overview(marks.clone(), false, line_height, p);
        let overview_right = diff_overview(marks, true, line_height, p);

        let scroll_wrap = div()
            .relative()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .pl(px(12.))
                    .pr(px(16.))
                    .child(list),
            )
            .child(overview_left)
            .child(overview_right)
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .right(px(1.))
                    .bottom(px(0.))
                    .w(px(8.))
                    .child(
                        gpui_component::scroll::Scrollbar::vertical(&self.git_diff_scroll)
                            .mode(gpui_component::scroll::ScrollbarMode::Scrolling)
                            .viewport_from_layout()
                            .styles(move |styles| {
                                styles
                                    .track(|track| {
                                        track.width(px(8.)).bg(gpui::transparent_black())
                                    })
                                    .thumb(|thumb| {
                                        thumb
                                            .width(px(6.))
                                            .radius(px(3.))
                                            .inset(px(1.))
                                            .bg(p.fg_muted.opacity(0.45))
                                    })
                                    .thumb_hover(|thumb| {
                                        thumb.width(px(8.)).radius(px(4.)).inset(px(0.)).bg(p.fg2)
                                    })
                            }),
                    ),
            );

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .bg(p.bg)
            .child(file_header)
            .child(column_header)
            .child(scroll_wrap)
            .into_any_element()
    }

    /// 变更页切换到上一个 / 下一个文件（循环）。
    pub(super) fn git_diff_file_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let total = self.git.changes.len();
        if total == 0 {
            return;
        }
        let current = self.git.selected_file.clone().and_then(|file| {
            self.git
                .changes
                .iter()
                .position(|change| change.path.to_string_lossy().replace(['\\', '/'], "/") == file)
        });
        let next = current
            .map(|index| {
                if forward {
                    (index + 1) % total
                } else if index == 0 {
                    total - 1
                } else {
                    index - 1
                }
            })
            .unwrap_or(0);
        let file = self
            .git
            .changes
            .get(next)
            .map(|change| change.path.to_string_lossy().replace(['\\', '/'], "/"));
        if let Some(file) = file {
            self.select_git_file(file, cx);
        }
    }

    /// 上一个 / 下一个差异块跳转（跨改动块循环，并滚动到对应行）。
    pub(super) fn git_diff_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let view = &self.git_diff_view;
        if view.change_rows.is_empty() {
            return;
        }
        let count = view.change_rows.len();
        // 当前滚动位置对应的改动块：取首个不小于当前顶部的行（简化：按游标循环）。
        let cursor = self.git.diff_change_cursor % count;
        let next = if forward {
            (cursor + 1) % count
        } else if cursor == 0 {
            count - 1
        } else {
            cursor - 1
        };
        self.git.diff_change_cursor = next;
        let row = view.change_rows[next];
        self.git_diff_scroll
            .scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// 展开或折叠指定序号的未改动片段并重建视图。
    pub(super) fn toggle_git_diff_fold(&mut self, fold_id: usize, cx: &mut Context<Self>) {
        if self.git.diff_expanded.contains(&fold_id) {
            self.git.diff_expanded.remove(&fold_id);
        } else {
            self.git.diff_expanded.insert(fold_id);
        }
        // 记录展开后当前视图首行的锚点：以折叠序号在行列表中的位置近似保持。
        self.rebuild_git_diff_view();
        cx.notify();
    }

    /// 日志视图：提交历史搜索与 cherry-pick。
    pub(super) fn render_git_log_view(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        // 日志视图（含提交历史搜索与 cherry-pick）
        let commits = if !self.git.log_query.trim().is_empty() && !self.git.log_filtered.is_empty()
        {
            self.git.log_filtered.clone()
        } else {
            self.git.log.clone()
        };
        let query_label = if self.git.log_query.trim().is_empty() {
            "搜索提交历史…".to_owned()
        } else {
            self.git.log_query.clone()
        };
        let toolbar = h_flex()
            .gap(px(6.))
            .items_center()
            .child(
                div()
                    .id("git-log-search-open")
                    .flex_1()
                    .flex()
                    .items_center()
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .text_size(ui_px(12.))
                    .text_color(if self.git.log_query.trim().is_empty() {
                        p.fg_muted
                    } else {
                        p.fg
                    })
                    .cursor_pointer()
                    .hover(move |style| style.border_color(p.border_strong))
                    .on_click(cx.listener(|this, _, window, cx| {
                        let current = this.git.log_query.clone();
                        this.prompt_state = Some(InputPrompt {
                            title: "搜索提交历史".into(),
                            action: PromptAction::GitLogSearch,
                        });
                        let placeholder: SharedString = "说明关键词 / 作者 / 哈希前缀".into();
                        this.prompt_input.update(cx, |state, cx| {
                            state.set_placeholder(placeholder, window, cx);
                            state.set_value(current, window, cx);
                            state.focus(window, cx);
                        });
                        cx.notify();
                    }))
                    .child(query_label),
            )
            .when(!self.git.log_query.trim().is_empty(), |this| {
                this.child(
                    div()
                        .id("git-log-search-clear")
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(5.))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border_strong)
                        .text_size(ui_px(11.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.git.log_query.clear();
                            this.git.log_filtered.clear();
                            if !this.is_remote_session() {
                                this.refresh_git(cx);
                            }
                            cx.notify();
                        }))
                        .child("清除"),
                )
            });
        let mut log_list = div()
            .id("git-log")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(2.));
        if commits.is_empty() {
            log_list = log_list.child(
                div()
                    .p(px(8.))
                    .text_color(p.fg_muted)
                    .text_size(ui_px(12.))
                    .child("没有匹配的提交"),
            );
        }
        let remote = self.is_remote_session();
        for (index, commit) in commits.into_iter().enumerate() {
            let graph = if commit.parents.len() > 1 {
                "◆"
            } else {
                "●"
            };
            let id = commit.id.clone();
            log_list = log_list.child(
                h_flex()
                    .id(("git-log-row", index))
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(6.))
                    .items_center()
                    .border_b_1()
                    .border_color(p.border)
                    .hover(move |style| style.bg(p.hover))
                    .child(div().text_color(p.accent_text).child(graph))
                    .child(
                        div()
                            .w(px(64.))
                            .text_color(p.warn)
                            .text_size(ui_px(12.))
                            .child(commit.id.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(ui_px(12.))
                            .child(commit.summary.clone()),
                    )
                    .child(
                        div()
                            .text_color(p.fg_muted)
                            .text_size(ui_px(11.))
                            .child(commit.author.clone()),
                    )
                    .when(!remote, |this| {
                        this.child(tool_button(
                            SharedString::from(format!("git-cherry-{index}")),
                            IconName::GitMerge,
                            p,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.cherry_pick_commit(id.clone(), cx);
                            }),
                        ))
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .gap(px(8.))
            .child(toolbar)
            .child(log_list)
            .into_any_element()
    }

    /// 逐行 Blame 侧栏（仅当启用且当前文件匹配时显示）。
    pub(super) fn render_blame_column(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.git.blame_enabled {
            return None;
        }
        let tab = self.tabs.get(self.active_tab)?;
        let path = tab.path.as_ref()?;
        let root = self.workspace.root()?;
        let relative = crate::workspace::relative_path(root, path);
        if self.git.blame_file.as_deref() != Some(relative.as_str()) {
            return None;
        }
        let lines = self.git.blame_lines.clone();
        let mut column = div()
            .id("blame-column")
            .w(px(230.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .h_full()
            .min_h(px(0.))
            .border_l_1()
            .border_color(p.border)
            .bg(p.surface)
            .text_size(ui_px(11.))
            .child(
                h_flex()
                    .h(px(28.))
                    .px(px(8.))
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(p.border)
                    .text_color(p.fg_muted)
                    .child("Blame")
                    .child(
                        div()
                            .id("blame-close")
                            .px(px(6.))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_blame(cx);
                            }))
                            .child("关闭"),
                    ),
            );
        let mut list = div()
            .id("blame-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        for line in lines {
            let line_no = line.line;
            list = list.child(
                div()
                    .id(("blame-line", line_no))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(1.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.goto_outline_line(line_no.saturating_sub(1), window, cx);
                    }))
                    .child(
                        div()
                            .w(px(32.))
                            .text_color(p.fg_muted)
                            .child(line_no.to_string()),
                    )
                    .child(
                        div()
                            .w(px(48.))
                            .text_color(p.warn)
                            .child(line.commit.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(p.fg2)
                            .child(line.author.clone()),
                    ),
            );
        }
        column = column.child(list);
        Some(column.into_any_element())
    }
}

/// Git 侧栏文件夹节点。
#[derive(Default)]
pub(super) struct GitFolder {
    name: String,
    path: String,
    files: Vec<usize>,
    children: std::collections::BTreeMap<String, GitFolder>,
}

impl GitFolder {
    pub(super) fn insert(&mut self, parts: &[&str], index: usize) {
        let Some((head, rest)) = parts.split_first() else {
            self.files.push(index);
            return;
        };
        let path = if self.path.is_empty() {
            (*head).to_owned()
        } else {
            format!("{}/{}", self.path, head)
        };
        let child = self
            .children
            .entry((*head).to_owned())
            .or_insert_with(|| GitFolder {
                name: (*head).to_owned(),
                path,
                files: Vec::new(),
                children: std::collections::BTreeMap::new(),
            });
        child.insert(rest, index);
    }

    pub(super) fn file_count(&self) -> usize {
        self.files.len()
            + self
                .children
                .values()
                .map(GitFolder::file_count)
                .sum::<usize>()
    }
}

/// 按文件夹树形展开 Git 侧栏变更行（与资源管理器一致的缩进、行高与单子目录链合并）。
#[derive(Clone, Copy)]
pub(super) struct GitTreeMetrics {
    indent: f32,
    row_height: f32,
}

pub(super) fn git_change_tree_elements(
    git: &GitCommitState,
    changes: &[openstark_git::Change],
    include: impl Fn(&openstark_git::Change) -> bool,
    depth: usize,
    metrics: GitTreeMetrics,
    p: Palette,
    cx: &mut Context<AppShell>,
) -> Vec<gpui::AnyElement> {
    let mut root = GitFolder::default();
    for (index, change) in changes.iter().enumerate() {
        if !include(change) {
            continue;
        }
        let relative = change.path.to_string_lossy().replace('\\', "/");
        let parts: Vec<&str> = relative.split('/').collect();
        if parts.len() > 1 {
            root.insert(&parts[..parts.len() - 1], index);
        } else {
            root.files.push(index);
        }
    }
    // 与资源管理器一致：同一层文件夹在前、文件在后，均按名称不区分大小写排序
    let mut folders: Vec<&GitFolder> = root.children.values().collect();
    folders.sort_by_key(|folder| folder.name.to_ascii_lowercase());
    let mut files = root.files.clone();
    files.sort_by_key(|&index| git_file_sort_key(changes, index));
    let mut out = Vec::new();
    for folder in folders {
        git_folder_elements(folder, changes, git, depth, metrics, p, cx, &mut out);
    }
    for index in files {
        if let Some(change) = changes.get(index) {
            out.push(git_change_row(index, change, git, depth, metrics, p, cx));
        }
    }
    out
}

/// 文件排序键：文件名小写（用于与资源管理器一致的同层排序）。
fn git_file_sort_key(changes: &[openstark_git::Change], index: usize) -> String {
    changes
        .get(index)
        .map(|change| {
            let path = change.path.to_string_lossy().replace('\\', "/");
            path.rsplit('/')
                .next()
                .unwrap_or(&path)
                .to_ascii_lowercase()
        })
        .unwrap_or_default()
}

/// 合并单子目录链：返回 (链尾目录, 合并显示名, 链上中间目录直接包含的文件下标)。
fn git_folder_chain(folder: &GitFolder) -> (&GitFolder, String, Vec<usize>) {
    let mut current = folder;
    let mut name = folder.name.clone();
    let mut files = Vec::new();
    loop {
        if current.files.is_empty() && current.children.len() == 1 {
            files.extend(current.files.iter().copied());
            let child = current.children.values().next().expect("single child");
            name = format!("{}/{}", name, child.name);
            current = child;
        } else {
            break;
        }
    }
    (current, name, files)
}

/// 渲染文件夹节点：与资源管理器相同的行高、缩进与图标布局。
#[allow(clippy::too_many_arguments)]
fn git_folder_elements(
    folder: &GitFolder,
    changes: &[openstark_git::Change],
    git: &GitCommitState,
    depth: usize,
    metrics: GitTreeMetrics,
    p: Palette,
    cx: &mut Context<AppShell>,
    out: &mut Vec<gpui::AnyElement>,
) {
    let (tail, display_name, chain_files) = git_folder_chain(folder);
    let collapsed = git.collapsed_folders.contains(&tail.path);
    let path_toggle = tail.path.clone();
    let count = tail.file_count() + chain_files.len();
    out.push(
        div()
            .id(SharedString::from(format!("git-folder-{}", tail.path)))
            .flex()
            .items_center()
            .gap(px(4.))
            .w_full()
            .pl(px(8. + depth as f32 * metrics.indent))
            .pr(px(6.))
            .h(px(metrics.row_height))
            .min_h(px(metrics.row_height))
            .max_h(px(metrics.row_height))
            .flex_shrink_0()
            .rounded(px(5.))
            .cursor_pointer()
            .text_size(ui_px(12.))
            .text_color(p.fg2)
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.git.collapsed_folders.remove(&path_toggle) {
                    this.git.collapsed_folders.insert(path_toggle.clone());
                }
                cx.notify();
            }))
            .child(
                Icon::new(if collapsed {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronDown
                })
                .with_size(px(13.))
                .text_color(p.fg_muted),
            )
            .child(folder_icon(FolderKind::Normal, p))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(display_name.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_none()
                    .min_w(px(18.))
                    .h(px(16.))
                    .px(px(5.))
                    .rounded(px(5.))
                    .text_size(ui_px(11.))
                    .text_color(p.fg_muted)
                    .child(count.to_string()),
            )
            .into_any_element(),
    );
    if collapsed {
        return;
    }
    // 文件夹在前、文件在后，同层按名称不区分大小写排序
    let mut subfolders: Vec<&GitFolder> = tail.children.values().collect();
    subfolders.sort_by_key(|folder| folder.name.to_ascii_lowercase());
    for child in subfolders {
        git_folder_elements(child, changes, git, depth + 1, metrics, p, cx, out);
    }
    let mut files: Vec<usize> = chain_files
        .iter()
        .chain(tail.files.iter())
        .copied()
        .collect();
    files.sort_by_key(|&index| git_file_sort_key(changes, index));
    for index in files {
        if let Some(change) = changes.get(index) {
            out.push(git_change_row(
                index,
                change,
                git,
                depth + 1,
                metrics,
                p,
                cx,
            ));
        }
    }
}

/// 渲染 Git 侧栏中的单个变更文件行（可点击行带底色与边框，无暂存/回滚图标）。
fn git_change_row(
    index: usize,
    change: &openstark_git::Change,
    git: &GitCommitState,
    depth: usize,
    metrics: GitTreeMetrics,
    p: Palette,
    cx: &mut Context<AppShell>,
) -> gpui::AnyElement {
    let file = change.path.to_string_lossy().replace('\\', "/");
    let name = file.rsplit('/').next().unwrap_or(&file).to_owned();
    let letter = change.letter();
    let is_selected = git.selected_file.as_deref() == Some(file.as_str());
    let color = git_status_color(letter, p);
    let is_checked = git.checked.contains(&file);
    let file_for_click = file.clone();
    let file_for_check = file.clone();
    let file_for_menu = file.clone();
    div()
        .id(("git-change", index))
        .flex()
        .items_center()
        .gap(px(4.))
        .w_full()
        .pl(px(8. + depth as f32 * metrics.indent))
        .pr(px(6.))
        .h(px(metrics.row_height))
        .min_h(px(metrics.row_height))
        .max_h(px(metrics.row_height))
        .flex_shrink_0()
        .rounded(px(5.))
        .text_color(p.fg)
        .when(is_selected, |this| this.bg(p.row_selected))
        .cursor_pointer()
        .hover(move |style| style.bg(p.hover))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.select_git_file(file_for_click.clone(), cx);
            if !matches!(
                this.tabs.get(this.active_tab).map(|tab| &tab.content),
                Some(TabContent::GitCommit)
            ) {
                this.open_git_commit(cx);
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.context_menu = Some(ContextMenu {
                    kind: ContextMenuKind::GitChange {
                        file: file_for_menu.clone(),
                    },
                    x: f32::from(event.position.x) + 2.,
                    y: f32::from(event.position.y) + 16.,
                });
                cx.notify();
                cx.stop_propagation();
            }),
        )
        .child(
            div()
                .id(("git-check", index))
                .flex()
                .items_center()
                .justify_center()
                .flex_none()
                .size(px(14.))
                .rounded(px(4.))
                .border_1()
                .border_color(if is_checked {
                    p.accent
                } else {
                    p.border_strong
                })
                .bg(if is_checked { p.accent } else { p.surface })
                .cursor_pointer()
                .text_size(ui_px(10.))
                .text_color(gpui::white())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if !this.git.checked.remove(&file_for_check) {
                        this.git.checked.insert(file_for_check.clone());
                    }
                    cx.notify();
                }))
                .when(is_checked, |this| this.child("✓")),
        )
        .child(file_type_icon(&name))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(ui_px(12.))
                .text_color(if is_selected { p.fg } else { color })
                .child(name),
        )
        .child(
            div()
                .flex_none()
                .w(px(8.))
                .text_color(color)
                .text_size(ui_px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(letter.to_string()),
        )
        .into_any_element()
}

/// 语法高亮查找：取某行文本在整段文本中的字节范围。
fn diff_line_highlights(
    model: &crate::git_diff::GitDiff,
    side_new: bool,
    line_index: usize,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    if side_new {
        model.new_line_highlights(line_index).to_vec()
    } else {
        model.old_line_highlights(line_index).to_vec()
    }
}

/// 把语法高亮范围裁剪到行文本内并叠加行内改动强调（背景）。
fn merge_line_highlights(
    line_len: usize,
    syntax: &[(std::ops::Range<usize>, HighlightStyle)],
    inline: &[std::ops::Range<usize>],
    inline_bg: gpui::Hsla,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let mut out: Vec<(std::ops::Range<usize>, HighlightStyle)> = syntax
        .iter()
        .filter_map(|(range, style)| {
            let start = range.start.min(line_len);
            let end = range.end.min(line_len);
            (start < end).then_some((start..end, *style))
        })
        .collect();
    out.sort_by_key(|(range, _)| range.start);
    // 行内强调：与语法高亮相交时保留语法颜色并加背景。
    for inline_range in inline {
        let start = inline_range.start.min(line_len);
        let end = inline_range.end.min(line_len);
        if start >= end {
            continue;
        }
        let mut replacements: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
        for (range, style) in &out {
            if range.end <= start || range.start >= end {
                continue;
            }
            let overlap_start = range.start.max(start);
            let overlap_end = range.end.min(end);
            if overlap_start < overlap_end {
                let mut merged = *style;
                merged.background_color = Some(inline_bg);
                replacements.push((overlap_start..overlap_end, merged));
            }
        }
        if replacements.is_empty() {
            let style = HighlightStyle {
                background_color: Some(inline_bg),
                ..Default::default()
            };
            replacements.push((start..end, style));
        }
        // 移除原有覆盖范围，用弹窗式重建（按位置插入）。
        let mut rebuilt: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
        for (range, style) in &out {
            if range.end <= start || range.start >= end {
                rebuilt.push((range.clone(), *style));
            } else {
                if range.start < start {
                    rebuilt.push((range.start..start, *style));
                }
                if range.end > end {
                    rebuilt.push((end..range.end, *style));
                }
            }
        }
        rebuilt.extend(replacements);
        rebuilt.sort_by_key(|(range, _)| range.start);
        out = rebuilt;
    }
    out
}

/// 工具栏图标按钮外框。
fn diff_toolbar_button(id: &'static str, _p: Palette) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(5.))
}

/// 「更多」菜单条目。
fn diff_menu_item(
    id: &'static str,
    active: bool,
    p: Palette,
    label: &'static str,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(10.))
        .py(px(6.))
        .rounded(px(5.))
        .cursor_pointer()
        .text_size(ui_px(12.))
        .text_color(if active { p.fg } else { p.fg2 })
        .when(active, |this| this.bg(p.tint).text_color(p.accent_text))
        .hover(move |style| style.bg(p.hover).text_color(p.fg))
        .child(label)
}

/// 两侧滚动条旁的变更概览条：按行比例绘制修改 / 新增 / 删除块。
fn diff_overview(
    marks: Vec<(f32, f32, crate::git_diff::DiffMark)>,
    right_side: bool,
    _line_height: gpui::Pixels,
    p: Palette,
) -> gpui::AnyElement {
    use crate::git_diff::DiffMark;
    let mut bar = div()
        .absolute()
        .top(px(2.))
        .bottom(px(2.))
        .w(px(5.))
        .when(right_side, |this| this.right(px(10.)))
        .when(!right_side, |this| this.left(px(2.)));
    for (start, span, kind) in marks {
        let color = match kind {
            DiffMark::Modify => p.diff_mod_inline,
            DiffMark::Add => p.success.opacity(0.75),
            DiffMark::Delete => p.danger.opacity(0.75),
        };
        bar = bar.child(
            div()
                .absolute()
                .top(relative(start))
                .h(relative(span))
                .left(px(0.))
                .right(px(0.))
                .bg(color),
        );
    }
    bar.into_any_element()
}

/// 渲染并排视图中单侧的一格：代码 + 行号 / 行号 + 勾选框 + 代码。
#[allow(clippy::too_many_arguments)]
fn render_git_diff_cell(
    lineno: Option<u32>,
    text: Option<&SharedString>,
    side_new: bool,
    line_index: Option<usize>,
    inline: &[std::ops::Range<usize>],
    model: &crate::git_diff::GitDiff,
    code_bg: Option<gpui::Hsla>,
    gutter_bg: Option<gpui::Hsla>,
    marker: bool,
    font_size: gpui::Pixels,
    line_height: gpui::Pixels,
    p: Palette,
) -> gpui::AnyElement {
    let inline_bg = p.diff_mod_inline;
    let number = lineno
        .map(|no| format!("{no:>4}"))
        .unwrap_or_else(|| "    ".to_owned());
    let gutter = div()
        .flex_none()
        .h_full()
        .w(px(44.))
        .pr(px(8.))
        .flex()
        .items_center()
        .justify_end()
        .text_align(gpui::TextAlign::Right)
        .text_size(px(11.))
        .text_color(p.fg_muted.opacity(0.85))
        .when_some(gutter_bg, |this, bg| this.bg(bg))
        .child(number);
    let sign = div()
        .flex_none()
        .h_full()
        .w(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .text_color(p.fg2)
        .when_some(gutter_bg, |this, bg| this.bg(bg))
        .when(marker, |this| {
            if side_new {
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(13.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(p.fg2)
                        .text_size(px(9.))
                        .text_color(p.fg2)
                        .child("✓"),
                )
            } else {
                this.child(div().text_size(px(12.)).child("»"))
            }
        });
    let mut code = div()
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .flex()
        .items_center()
        .overflow_hidden()
        .pl(px(6.))
        .pr(px(4.))
        .whitespace_nowrap()
        .when_some(code_bg, |this, bg| this.bg(bg));
    if let Some(text) = text {
        let syntax = line_index
            .map(|index| diff_line_highlights(model, side_new, index))
            .unwrap_or_default();
        let highlights = merge_line_highlights(text.len(), &syntax, inline, inline_bg);
        code = code
            .text_color(p.fg)
            .child(StyledText::new(text.clone()).with_highlights(highlights));
    }
    if side_new {
        h_flex()
            .h_full()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .text_size(font_size)
            .line_height(line_height)
            .child(gutter)
            .child(sign)
            .child(code)
            .into_any_element()
    } else {
        h_flex()
            .h_full()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .text_size(font_size)
            .line_height(line_height)
            .child(code)
            .child(gutter)
            .child(sign)
            .into_any_element()
    }
}

/// 渲染变更页并排/统一视图的单行。
#[allow(clippy::too_many_arguments)]
fn render_git_diff_row(
    row_ix: usize,
    split: bool,
    view: &crate::git_diff::GitDiffView,
    model: &crate::git_diff::GitDiff,
    mono: &SharedString,
    font_size: gpui::Pixels,
    line_height: gpui::Pixels,
    p: Palette,
    shell: Entity<AppShell>,
) -> gpui::AnyElement {
    use crate::git_diff::{GitDiffRow, GitUnifiedRow};
    let fold_button =
        |fold_id: usize, count: usize, shell: Entity<AppShell>, id_key: (&'static str, usize)| {
            div()
                .id(id_key)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .hover(move |style| style.text_color(p.fg))
                .child(Icon::new(IconName::ChevronDown).with_size(px(11.)))
                .child(format!("{count} 行未改动"))
                .on_click(move |_, _, cx| {
                    shell.update(cx, |shell, cx| {
                        shell.toggle_git_diff_fold(fold_id, cx);
                    });
                })
        };
    let slash_run = || {
        div()
            .flex_1()
            .ml(px(10.))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(px(10.))
            .text_color(p.fg_muted.opacity(0.45))
            .child("/".repeat(400))
    };
    let fold_bar = |fold_id: usize, count: usize, shell: Entity<AppShell>| {
        h_flex()
            .items_center()
            .h(line_height)
            .w_full()
            .text_size(px(11.))
            .text_color(p.fg_muted)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w(px(0.))
                    .px(px(8.))
                    .overflow_hidden()
                    .child(fold_button(
                        fold_id,
                        count,
                        shell.clone(),
                        ("diff-fold-l", row_ix),
                    ))
                    .child(slash_run()),
            )
            .when(split, |this| {
                this.child(
                    div()
                        .flex_none()
                        .w(px(28.))
                        .h_full()
                        .border_l_1()
                        .border_r_1()
                        .border_color(p.border.opacity(0.45)),
                )
            })
            .when(split, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.))
                        .pl(px(84.))
                        .overflow_hidden()
                        .child(fold_button(fold_id, count, shell, ("diff-fold-r", row_ix)))
                        .child(slash_run()),
                )
            })
    };

    if split {
        match &view.rows[row_ix] {
            GitDiffRow::Fold { id, count } => {
                // 折叠条横跨整行，并在中间分隔带处断开视觉
                let fold_id = *id;
                let count = *count;
                fold_bar(fold_id, count, shell).into_any_element()
            }
            GitDiffRow::Unchanged {
                old_no,
                new_no,
                old_index,
                new_index,
                text,
                range: _,
            } => h_flex()
                .items_center()
                .h(line_height)
                .w_full()
                .font(editor_font(mono.clone()))
                .text_size(font_size)
                .line_height(line_height)
                .child(render_git_diff_cell(
                    Some(*old_no),
                    Some(text),
                    false,
                    Some(*old_index),
                    &[],
                    model,
                    None,
                    None,
                    false,
                    font_size,
                    line_height,
                    p,
                ))
                .child(
                    div()
                        .flex_none()
                        .w(px(28.))
                        .h_full()
                        .border_l_1()
                        .border_r_1()
                        .border_color(p.border.opacity(0.45)),
                )
                .child(render_git_diff_cell(
                    Some(*new_no),
                    Some(text),
                    true,
                    Some(*new_index),
                    &[],
                    model,
                    None,
                    None,
                    false,
                    font_size,
                    line_height,
                    p,
                ))
                .into_any_element(),
            GitDiffRow::Change {
                old,
                new,
                old_inline,
                new_inline,
            } => {
                let modify = old.is_some() && new.is_some();
                let deleted = old.is_some() && new.is_none();
                let added = old.is_none() && new.is_some();
                let (left_code, left_gutter) = if modify {
                    (Some(p.diff_mod_bg), Some(p.diff_mod_gutter_bg))
                } else if deleted {
                    (Some(p.diff_del_bg), Some(p.diff_del_gutter_bg))
                } else {
                    (None, None)
                };
                let (right_code, right_gutter) = if modify {
                    (Some(p.diff_mod_bg), Some(p.diff_mod_gutter_bg))
                } else if added {
                    (Some(p.diff_add_bg), Some(p.diff_add_gutter_bg))
                } else {
                    (None, None)
                };
                let mid_bg = if modify {
                    Some(p.diff_mod_inline)
                } else if deleted {
                    Some(p.diff_del_gutter_bg)
                } else if added {
                    Some(p.diff_add_gutter_bg)
                } else {
                    None
                };
                let empty_bg = p.surface2.opacity(0.35);
                h_flex()
                    .items_center()
                    .h(line_height)
                    .w_full()
                    .font(editor_font(mono.clone()))
                    .text_size(font_size)
                    .line_height(line_height)
                    .child(match old {
                        Some(cell) => render_git_diff_cell(
                            Some(cell.lineno),
                            Some(&cell.text),
                            false,
                            Some(cell.index),
                            old_inline,
                            model,
                            left_code,
                            left_gutter,
                            true,
                            font_size,
                            line_height,
                            p,
                        ),
                        None => render_git_diff_cell(
                            None,
                            None,
                            false,
                            None,
                            &[],
                            model,
                            Some(empty_bg),
                            Some(empty_bg),
                            false,
                            font_size,
                            line_height,
                            p,
                        ),
                    })
                    .child(
                        div()
                            .flex_none()
                            .w(px(28.))
                            .h_full()
                            .border_l_1()
                            .border_r_1()
                            .border_color(p.border.opacity(0.45))
                            .when_some(mid_bg, |this, bg| this.bg(bg)),
                    )
                    .child(match new {
                        Some(cell) => render_git_diff_cell(
                            Some(cell.lineno),
                            Some(&cell.text),
                            true,
                            Some(cell.index),
                            new_inline,
                            model,
                            right_code,
                            right_gutter,
                            true,
                            font_size,
                            line_height,
                            p,
                        ),
                        None => render_git_diff_cell(
                            None,
                            None,
                            true,
                            None,
                            &[],
                            model,
                            Some(empty_bg),
                            Some(empty_bg),
                            false,
                            font_size,
                            line_height,
                            p,
                        ),
                    })
                    .into_any_element()
            }
        }
    } else {
        match &view.unified[row_ix] {
            GitUnifiedRow::Fold { id, count } => {
                let fold_id = *id;
                let count = *count;
                fold_bar(fold_id, count, shell).into_any_element()
            }
            GitUnifiedRow::Unchanged {
                old_no,
                new_no,
                text,
                old_index,
                new_index,
                range: _,
            } => {
                let _ = (old_index, new_index);
                h_flex()
                    .items_center()
                    .h(line_height)
                    .w_full()
                    .font(editor_font(mono.clone()))
                    .text_size(font_size)
                    .line_height(line_height)
                    .child(
                        div()
                            .flex_none()
                            .w(px(44.))
                            .pr(px(8.))
                            .text_align(gpui::TextAlign::Right)
                            .text_size(px(11.))
                            .text_color(p.fg_muted.opacity(0.85))
                            .child(format!("{old_no:>4}")),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(44.))
                            .pr(px(8.))
                            .text_align(gpui::TextAlign::Right)
                            .text_size(px(11.))
                            .text_color(p.fg_muted.opacity(0.85))
                            .child(format!("{new_no:>4}")),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(16.))
                            .text_color(p.fg_muted)
                            .child(" "),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .pl(px(6.))
                            .text_color(p.fg2)
                            .child(text.clone()),
                    )
                    .into_any_element()
            }
            GitUnifiedRow::Removed {
                old_no,
                text,
                old_index,
                range: _,
                inline,
            } => {
                let syntax = diff_line_highlights(model, false, *old_index);
                let highlights =
                    merge_line_highlights(text.len(), &syntax, inline, p.diff_mod_inline);
                h_flex()
                    .items_center()
                    .h(line_height)
                    .w_full()
                    .bg(p.diff_del_bg)
                    .font(editor_font(mono.clone()))
                    .text_size(font_size)
                    .line_height(line_height)
                    .child(
                        div()
                            .flex_none()
                            .w(px(44.))
                            .pr(px(8.))
                            .text_align(gpui::TextAlign::Right)
                            .text_size(px(11.))
                            .text_color(p.fg_muted.opacity(0.85))
                            .bg(p.diff_del_gutter_bg)
                            .child(format!("{old_no:>4}")),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(44.))
                            .h_full()
                            .bg(p.diff_del_gutter_bg),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(16.))
                            .text_color(p.danger)
                            .bg(p.diff_del_gutter_bg)
                            .child("−"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .pl(px(6.))
                            .text_color(p.fg)
                            .child(StyledText::new(text.clone()).with_highlights(highlights)),
                    )
                    .into_any_element()
            }
            GitUnifiedRow::Added {
                new_no,
                text,
                new_index,
                range: _,
                inline,
            } => {
                let syntax = diff_line_highlights(model, true, *new_index);
                let highlights =
                    merge_line_highlights(text.len(), &syntax, inline, p.diff_mod_inline);
                h_flex()
                    .items_center()
                    .h(line_height)
                    .w_full()
                    .bg(p.diff_add_bg)
                    .font(editor_font(mono.clone()))
                    .text_size(font_size)
                    .line_height(line_height)
                    .child(
                        div()
                            .flex_none()
                            .w(px(44.))
                            .h_full()
                            .bg(p.diff_add_gutter_bg),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(44.))
                            .pr(px(8.))
                            .text_align(gpui::TextAlign::Right)
                            .text_size(px(11.))
                            .text_color(p.fg_muted.opacity(0.85))
                            .bg(p.diff_add_gutter_bg)
                            .child(format!("{new_no:>4}")),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(16.))
                            .text_color(p.success)
                            .bg(p.diff_add_gutter_bg)
                            .child("+"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .pl(px(6.))
                            .text_color(p.fg)
                            .child(StyledText::new(text.clone()).with_highlights(highlights)),
                    )
                    .into_any_element()
            }
        }
    }
}

impl AppShell {
    pub(super) fn prompt_new_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let action = if self.remote.session.is_some() {
            PromptAction::RemoteNewBranch
        } else {
            PromptAction::NewBranch
        };
        self.open_prompt(
            "新建分支（从当前分支创建并切换）",
            "分支名，如 feature/login",
            "",
            action,
            window,
            cx,
        );
    }

    pub(super) fn checkout_branch_action(&mut self, name: String, cx: &mut Context<Self>) {
        self.confirm = Some(ConfirmRequest {
            title: "签出分支",
            message: format!("将签出分支 “{name}”。未提交的工作区修改可能会与新分支冲突。"),
            action: ConfirmAction::CheckoutBranch(name),
            alternate: None,
            choose: false,
        });
        cx.notify();
    }

    pub(super) fn do_checkout_branch_action(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if self.remote.session.is_some() {
            let name_bg = name.clone();
            self.call_remote_git(
                "git_checkout",
                serde_json::json!({ "name": name_bg }),
                move |shell, result| {
                    if let Err(err) = result {
                        shell.show_toast(format!("切换分支失败：{err}"));
                    }
                },
                cx,
            );
        } else if let Err(err) = openstark_git::checkout_branch(&root, &name) {
            self.show_toast(format!("切换分支失败：{err}"));
        }
        self.git.branch_popover = false;
        self.git.branch_menu = None;
        self.git.branch_collapsed.clear();
        if self.remote.session.is_none() {
            self.refresh_git(cx);
        }
        cx.notify();
    }

    pub(super) fn stash_save_action(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if self.remote.session.is_some() {
            self.call_remote_git(
                "git_stash_save",
                serde_json::json!({ "message": "openstark wip" }),
                |shell, result| match result {
                    Ok(_) => shell.git.feedback = Some("已保存到 Stash".into()),
                    Err(err) => shell.show_error_notification(format!("Stash 失败：{err}")),
                },
                cx,
            );
            cx.notify();
            return;
        }
        match openstark_git::stash_save(&root, "openstark wip") {
            Ok(_) => {
                self.git.feedback = Some("已保存到 Stash".into());
            }
            Err(err) => self.show_error_notification(format!("Stash 失败：{err}")),
        }
        self.refresh_git(cx);
        cx.notify();
    }

    pub(super) fn git_stage_all_action(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if self.remote.session.is_some() {
            self.call_remote_git(
                "git_stage_all",
                serde_json::json!({ "root": root.to_string_lossy() }),
                |shell, result| {
                    if let Err(err) = result {
                        shell.show_error_notification(format!("暂存失败：{err}"));
                    }
                },
                cx,
            );
        } else if let Err(err) = openstark_git::stage_all(&root) {
            self.show_error_notification(format!("暂存失败：{err}"));
        }
        self.refresh_git(cx);
        cx.notify();
    }

    pub(super) fn git_toggle_stage(&mut self, file: String, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        let staged = self
            .git
            .changes
            .iter()
            .find(|change| change.path.to_string_lossy().replace(['\\', '/'], "/") == file)
            .is_some_and(|change| change.staged());
        if self.remote.session.is_some() {
            let method = if staged { "git_unstage" } else { "git_stage" };
            self.call_remote_git(
                method,
                serde_json::json!({ "file": file }),
                |_shell, _result| {},
                cx,
            );
            cx.notify();
            return;
        }
        let result = if staged {
            openstark_git::unstage(&root, &file)
        } else {
            openstark_git::stage(&root, &file)
        };
        if let Err(err) = result {
            self.show_toast(format!("Git 操作失败：{err}"));
        }
        self.refresh_git(cx);
        cx.notify();
    }

    pub(super) fn git_rollback_file(&mut self, file: String, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if self.remote.session.is_some() {
            self.call_remote_git(
                "git_rollback_file",
                serde_json::json!({ "file": file }),
                move |shell, result| match result {
                    Ok(_) => shell.git.feedback = Some(format!("已回滚 {file}")),
                    Err(err) => shell.show_error_notification(format!("回滚失败：{err}")),
                },
                cx,
            );
            cx.notify();
            return;
        }
        match openstark_git::rollback_file(&root, &file) {
            Ok(()) => self.git.feedback = Some(format!("已回滚 {file}")),
            Err(err) => self.show_error_notification(format!("回滚失败：{err}")),
        }
        self.refresh_git(cx);
        cx.notify();
    }

    /// 切换当前编辑器标签的逐行 Blame 显示。
    pub(super) fn toggle_blame(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let tab_path = tab.path.clone();
        let remote = tab.remote.clone();
        let Some(path) = tab_path else {
            return;
        };
        if self.git.blame_enabled {
            self.git.blame_enabled = false;
            self.git.blame_lines.clear();
            self.git.blame_file = None;
            cx.notify();
            return;
        }
        if remote.is_some() || self.remote.session.is_some() {
            self.show_toast("逐行 Blame 仅支持本地仓库");
            cx.notify();
            return;
        }
        let Some(root) = self.workspace.root().map(Path::to_path_buf) else {
            return;
        };
        let relative = crate::workspace::relative_path(&root, &path);
        match openstark_git::blame(&root, &relative) {
            Ok(lines) => {
                self.git.blame_enabled = true;
                self.git.blame_lines = lines;
                self.git.blame_file = Some(relative);
            }
            Err(err) => self.show_toast(format!("Blame 失败：{err}")),
        }
        cx.notify();
    }

    pub(super) fn search_git_log(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        let query = self.git.log_query.trim().to_owned();
        if query.is_empty() {
            self.git.log_filtered.clear();
            if !self.is_remote_session() {
                self.refresh_git(cx);
            }
            cx.notify();
            return;
        }
        if self.is_remote_session() {
            let matches: Vec<openstark_git::CommitInfo> = self
                .git
                .log
                .iter()
                .filter(|commit| {
                    commit
                        .summary
                        .to_lowercase()
                        .contains(&query.to_lowercase())
                        || commit.author.to_lowercase().contains(&query.to_lowercase())
                        || commit.id.starts_with(&query)
                })
                .cloned()
                .collect();
            self.git.log_filtered = matches;
            cx.notify();
            return;
        }
        match openstark_git::search_log(&root, &query, 100) {
            Ok(commits) => self.git.log_filtered = commits,
            Err(err) => self.show_toast(format!("搜索提交历史失败：{err}")),
        }
        cx.notify();
    }

    pub(super) fn open_rebase_dialog(&mut self, upstream: &str, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if self.is_remote_session() {
            self.show_toast("交互式 rebase 仅支持本地仓库");
            cx.notify();
            return;
        }
        match openstark_git::rebase_todo(&root, upstream) {
            Ok(todos) if todos.is_empty() => {
                self.show_toast(format!("{upstream} 之后没有可变基的提交"));
            }
            Ok(todos) => {
                self.git.rebase_base = Some(upstream.to_owned());
                self.git.rebase_todos = Some(todos);
                self.git.branch_popover = false;
            }
            Err(err) => self.show_toast(format!("读取变基列表失败：{err}")),
        }
        cx.notify();
    }

    pub(super) fn cycle_rebase_action(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(todos) = self.git.rebase_todos.as_mut() else {
            return;
        };
        let Some(todo) = todos.get_mut(index) else {
            return;
        };
        todo.action = match todo.action.as_str() {
            "pick" => "reword".into(),
            "reword" => "drop".into(),
            "drop" => "squash".into(),
            "squash" => "fixup".into(),
            _ => "pick".into(),
        };
        cx.notify();
    }

    pub(super) fn apply_rebase(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        let Some(upstream) = self.git.rebase_base.clone() else {
            self.git.rebase_todos = None;
            return;
        };
        let Some(todos) = self.git.rebase_todos.take() else {
            return;
        };
        self.git.rebase_base = None;
        match openstark_git::interactive_rebase(&root, &upstream, &todos) {
            Ok(conflicts) if conflicts.is_empty() => {
                self.git.feedback = Some("变基完成".into());
            }
            Ok(conflicts) => {
                self.git.feedback = Some(format!(
                    "变基有 {} 个冲突（{}）；解决后可使用 git rebase --continue 或中止",
                    conflicts.len(),
                    conflicts
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            Err(err) => self.show_error_notification(format!("变基失败：{err}")),
        }
        self.refresh_git(cx);
        cx.notify();
    }

    pub(super) fn rebase_abort_action(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        match openstark_git::rebase_abort(&root) {
            Ok(()) => self.git.feedback = Some("变基已中止".into()),
            Err(err) => self.show_error_notification(format!("中止变基失败：{err}")),
        }
        self.refresh_git(cx);
        cx.notify();
    }

    pub(super) fn cherry_pick_commit(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if self.is_remote_session() {
            self.show_toast("cherry-pick 仅支持本地仓库");
            cx.notify();
            return;
        }
        match openstark_git::cherry_pick(&root, &id) {
            Ok(conflicts) if conflicts.is_empty() => {
                self.git.feedback = Some(format!("已 cherry-pick {id}"));
            }
            Ok(conflicts) => {
                self.git.feedback = Some(format!(
                    "cherry-pick {id} 有 {} 个冲突：{}",
                    conflicts.len(),
                    conflicts
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            Err(err) => self.show_error_notification(format!("cherry-pick 失败：{err}")),
        }
        self.refresh_git(cx);
        cx.notify();
    }

    pub(super) fn render_rebase_dialog(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let todos = self.git.rebase_todos.clone().unwrap_or_default();
        let mut dialog = div()
            .id("rebase-dialog")
            .w(px(560.))
            .max_h(px(480.))
            .flex()
            .flex_col()
            .gap(px(10.))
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
                    .child("交互式变基（点击动作循环 pick / reword / drop / squash / fixup）"),
            );
        let mut list = div()
            .id("rebase-todos")
            .flex()
            .flex_col()
            .gap(px(2.))
            .max_h(px(300.))
            .overflow_y_scroll();
        for (index, todo) in todos.iter().enumerate() {
            let is_drop = todo.action == "drop";
            list = list.child(
                div()
                    .id(("rebase-todo", index))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .bg(p.surface2)
                    .hover(move |style| style.bg(p.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.cycle_rebase_action(index, cx);
                    }))
                    .child(
                        div()
                            .w(px(56.))
                            .text_color(if is_drop { p.danger } else { p.accent_text })
                            .text_size(ui_px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(todo.action.clone()),
                    )
                    .child(div().w(px(60.)).text_color(p.warn).child(todo.id.clone()))
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(ui_px(12.))
                            .child(todo.summary.clone()),
                    ),
            );
        }
        dialog = dialog.child(list).child(
            h_flex()
                .justify_end()
                .gap(px(8.))
                .child(
                    div()
                        .id("rebase-cancel")
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .bg(p.surface2)
                        .text_size(ui_px(12.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.git.rebase_todos = None;
                            this.git.rebase_base = None;
                            cx.notify();
                        }))
                        .child("取消"),
                )
                .child(
                    div()
                        .id("rebase-abort")
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .bg(p.surface2)
                        .text_size(ui_px(12.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.rebase_abort_action(cx);
                        }))
                        .child("中止进行中的变基"),
                )
                .child(
                    div()
                        .id("rebase-apply")
                        .px(px(14.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .bg(p.accent)
                        .text_color(gpui::white())
                        .text_size(ui_px(12.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.apply_rebase(cx);
                        }))
                        .child("开始变基"),
                ),
        );
        div()
            .id("rebase-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(70.))
            .bg(p.overlay)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.git.rebase_todos = None;
                    this.git.rebase_base = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(dialog),
            )
    }
}

impl AppShell {
    /// Git 提交信息框与分支过滤框的输入订阅：双向同步侧栏/提交窗口文本并刷新 `@` 补全候选。
    pub(super) fn subscribe_git_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let commit_sub = cx.subscribe_in(
            &self.git_message,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    let text = this.git_message.read(cx).value().to_string();
                    if this.git_sidebar_message.read(cx).value() != text.as_str() {
                        this.git_sidebar_message.update(cx, |state, cx| {
                            state.set_value(text, window, cx);
                        });
                    }
                    this.refresh_commit_suggestions(cx);
                }
            },
        );
        self.subscriptions.push(commit_sub);
        let sidebar_commit_sub = cx.subscribe_in(
            &self.git_sidebar_message,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    let text = this.git_sidebar_message.read(cx).value().to_string();
                    if this.git_message.read(cx).value() != text.as_str() {
                        this.git_message.update(cx, |state, cx| {
                            state.set_value(text, window, cx);
                        });
                    }
                    this.refresh_commit_suggestions(cx);
                }
            },
        );
        self.subscriptions.push(sidebar_commit_sub);
        let branch_filter_sub = cx.subscribe(
            &self.git_branch_filter,
            |_this: &mut Self, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            },
        );
        self.subscriptions.push(branch_filter_sub);
    }
}
