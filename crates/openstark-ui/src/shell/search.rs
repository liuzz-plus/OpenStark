use super::*;

impl AppShell {
    /// 取消进行中的搜索（本地取消标记 / 远端 search_cancel 请求）。
    pub(super) fn cancel_search(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = &self.search.cancel {
            flag.cancel();
        }
        if let Some(task) = self.search.remote_task
            && let Some(session) = self.remote.session.clone()
        {
            let handle = session.workspace.handle.clone();
            let _ = handle.post("search_cancel", serde_json::json!({"task": task}));
        }
        self.search.feedback = Some("正在取消搜索…".into());
        cx.notify();
    }

    pub(super) fn search_globs(&self, cx: &App) -> (Vec<String>, Vec<String>) {
        let parse = |text: String| -> Vec<String> {
            text.split([',', '\n', ' ', ';'])
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        };
        let mut include = parse(self.search_include.read(cx).value().to_string());
        let mut exclude = parse(self.search_exclude.read(cx).value().to_string());
        // 工作区项目配置里的搜索过滤在输入框为空时作为默认
        let config = self.workspace.config();
        if include.is_empty() && !config.search_include.is_empty() {
            include = config.search_include.clone();
        }
        if exclude.is_empty() && !config.search_exclude.is_empty() {
            exclude = config.search_exclude.clone();
        }
        (include, exclude)
    }

    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search_query.read(cx).value().to_string();
        if query.trim().is_empty() {
            self.search.hits.clear();
            cx.notify();
            return;
        }
        if let Some(session) = self.remote.session.clone() {
            let handle = session.workspace.handle.clone();
            let root = session.connection.path.clone();
            let pattern = query.clone();
            let task_id = handle.allocate_session_id();
            self.search.searching = true;
            self.search.remote = true;
            self.start_search_spinner(cx);
            self.search.remote_task = Some(task_id);
            self.search.feedback = None;
            self.search.query = query.clone().into();
            let (include, exclude) = self.search_globs(cx);
            let options = serde_json::json!({
                "root": root,
                "pattern": pattern,
                "case_sensitive": self.search.case_sensitive,
                "regex": self.search.regex,
                "whole_word": self.search.whole_word,
                "include": include,
                "exclude": exclude,
            });
            let task = cx.background_executor().spawn(async move {
                let value = handle.call_with_id(task_id, "search", options)?;
                let hits: Vec<openstark_remote::protocol::RemoteHit> =
                    serde_json::from_value(value)?;
                Ok::<_, anyhow::Error>(crate::remote::to_search_hits(hits))
            });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |shell, cx| {
                    shell.search.searching = false;
                    shell.search.remote_task = None;
                    shell.search.feedback = None;
                    match result {
                        Ok(hits) => shell.search.hits = hits,
                        Err(err) => shell.search.feedback = Some(format!("搜索失败：{err}")),
                    }
                    cx.notify();
                });
            })
            .detach();
            cx.notify();
            return;
        }
        let Some(root) = self.workspace.root().map(Path::to_path_buf) else {
            self.show_toast("请先打开文件夹");
            cx.notify();
            return;
        };
        self.search.remote = false;
        let (include, exclude) = self.search_globs(cx);
        let options = SearchOptions {
            case_sensitive: self.search.case_sensitive,
            regex: self.search.regex,
            whole_word: self.search.whole_word,
            include,
            exclude,
            directories: Vec::new(),
        };
        let flag = CancelFlag::new();
        self.search.cancel = Some(flag.clone());
        self.search.searching = true;
        self.start_search_spinner(cx);
        self.search.query = query.clone().into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let hits = openstark_search::search_cancellable(&root, &query, &options, &flag);
                    let names = openstark_search::search_file_names(
                        &root,
                        query.trim(),
                        &SearchOptions {
                            whole_word: false,
                            ..options
                        },
                        &flag,
                    );
                    Ok::<_, openstark_search::SearchError>((hits?, names.unwrap_or_default()))
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                shell.search.searching = false;
                shell.search.feedback = None;
                match result {
                    Ok((hits, names)) => {
                        shell.search.hits = hits;
                        shell.search.name_hits = names;
                    }
                    Err(err) => shell.search.feedback = Some(format!("搜索失败：{err}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// 搜索进行期间驱动搜索按钮的 loading 动画（搜索结束后自动停止）。
    pub(super) fn start_search_spinner(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(110))
                    .await;
                let keep = this
                    .update(cx, |this, cx| {
                        if !this.search.searching {
                            return false;
                        }
                        this.search.spinner =
                            (this.search.spinner + 1) % SEARCH_SPINNER_FRAMES.len();
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    /// 「全部替换」先弹确认框，说明替换范围与数量。
    pub(super) fn request_replace_all(&mut self, cx: &mut Context<Self>) {
        let query = self.search_query.read(cx).value().trim().to_owned();
        let replacement = self.search_replace.read(cx).value().to_string();
        if query.is_empty() {
            self.show_toast("请先输入要查找的内容");
            return;
        }
        if replacement.is_empty() {
            self.show_toast("请先输入「替换为」的内容");
            return;
        }
        let count = self.search.hits.len();
        let scope = if count == 0 {
            "尚未搜索，将替换整个工作区中的所有匹配项".to_owned()
        } else {
            format!("共 {count} 处匹配，将替换整个工作区中的所有匹配项")
        };
        self.confirm = Some(ConfirmRequest {
            title: "全部替换",
            message: format!("将把 “{query}” 替换为 “{replacement}”。{scope}。此操作不可撤销。"),
            action: ConfirmAction::ReplaceAll,
            alternate: None,
            choose: false,
        });
        cx.notify();
    }

    pub(super) fn run_replace_all(&mut self, cx: &mut Context<Self>) {
        let query = self.search_query.read(cx).value().to_string();
        let replacement = self.search_replace.read(cx).value().to_string();
        if query.trim().is_empty() {
            return;
        }
        if let Some(session) = self.remote.session.clone() {
            let workspace = session.workspace.clone();
            let (include, exclude) = self.search_globs(cx);
            let options = serde_json::json!({
                "case_sensitive": self.search.case_sensitive,
                "regex": self.search.regex,
                "whole_word": self.search.whole_word,
                "include": include,
                "exclude": exclude,
            });
            self.search.feedback = Some("正在远端替换…".into());
            let task = cx
                .background_executor()
                .spawn(async move { workspace.replace_all(&query, &replacement, options) });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |shell, cx| {
                    match result {
                        Ok((files, total)) => {
                            shell.search.feedback =
                                Some(format!("已替换 {total} 处（{files} 个文件）"));
                        }
                        Err(err) => shell.search.feedback = Some(format!("替换失败：{err}")),
                    }
                    cx.notify();
                });
            })
            .detach();
            cx.notify();
            return;
        }
        let Some(root) = self.workspace.root().map(Path::to_path_buf) else {
            self.show_toast("请先打开文件夹");
            cx.notify();
            return;
        };
        let (include, exclude) = self.search_globs(cx);
        let options = SearchOptions {
            case_sensitive: self.search.case_sensitive,
            regex: self.search.regex,
            whole_word: self.search.whole_word,
            include,
            exclude,
            directories: Vec::new(),
        };
        let cancel = CancelFlag::new();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    openstark_search::replace_all(&root, &query, &replacement, &options, &cancel)
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                match result {
                    Ok(hits) => {
                        let total: usize = hits.iter().map(|hit| hit.count).sum();
                        shell.search.feedback = Some(format!("已替换 {total} 处"));
                    }
                    Err(err) => shell.search.feedback = Some(format!("替换失败：{err}")),
                }
                cx.notify();
            });
        })
        .detach();
        self.run_search(cx);
    }

    /// 打开（或聚焦）编辑器查找条；`replace_mode` 为 true 时同时展开替换行。
    pub(super) fn open_find_bar(
        &mut self,
        replace_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.active_editor_entity() else {
            return;
        };
        self.find.open = true;
        self.find.replace_open = replace_mode;
        self.find.target = Some(editor.clone());
        // 有选区时以选区文本作为查找内容（单行）
        let selected = editor.read(cx).selected_text().to_string();
        if !selected.is_empty() && !selected.contains('\n') {
            self.find_query.update(cx, |state, cx| {
                state.set_value(selected, window, cx);
            });
        }
        self.apply_find_to(editor, cx);
        if replace_mode {
            self.find_replace.update(cx, |state, cx| {
                state.focus(window, cx);
                state.select_all(window, cx);
            });
        } else {
            self.find_query.update(cx, |state, cx| {
                state.focus(window, cx);
                state.select_all(window, cx);
            });
        }
        cx.notify();
    }

    /// 把当前查找条内容应用到指定编辑器（无查询词时关闭高亮）。
    pub(super) fn apply_find_to(&mut self, editor: Entity<EditorState>, cx: &mut Context<Self>) {
        let query = self.find_query.read(cx).value().to_string();
        let case_insensitive = !self.find.case_sensitive;
        let whole_word = self.find.whole_word;
        editor.update(cx, |state, cx| {
            state.set_search_whole_word(whole_word, cx);
            if query.is_empty() {
                state.close_search(cx);
            } else {
                state.set_search_query(query, case_insensitive, cx);
            }
        });
        cx.notify();
    }

    /// 查找词或选项变化：重新应用到目标编辑器。
    pub(super) fn apply_find(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.find.target.clone() {
            self.apply_find_to(editor, cx);
        }
    }

    /// 跳到下一个（`step > 0`）或上一个匹配项。
    pub(super) fn find_step(&mut self, step: i32, cx: &mut Context<Self>) {
        let Some(editor) = self.find.target.clone() else {
            return;
        };
        editor.update(cx, |state, cx| {
            if step >= 0 {
                state.next_search_match(cx);
            } else {
                state.previous_search_match(cx);
            }
        });
        cx.notify();
    }

    /// 替换当前匹配项并跳到下一个。
    pub(super) fn find_replace_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.find.target.clone() else {
            return;
        };
        let replacement = self.find_replace.read(cx).value().to_string();
        editor.update(cx, |state, cx| {
            state.replace_current_search_match(&replacement, window, cx);
        });
        cx.notify();
    }

    /// 全部替换当前文件内的匹配项。
    pub(super) fn find_replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.find.target.clone() else {
            return;
        };
        let replacement = self.find_replace.read(cx).value().to_string();
        editor.update(cx, |state, cx| {
            state.replace_all_search_matches(&replacement, window, cx);
        });
        cx.notify();
    }

    /// 关闭查找条并清除编辑器内匹配高亮，焦点回到编辑器。
    pub(super) fn close_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        self.find.replace_open = false;
        if let Some(editor) = self.find.target.take() {
            editor.update(cx, |state, cx| {
                state.close_search(cx);
                state.focus(window, cx);
            });
        }
        cx.notify();
    }

    /// 标签切换后让查找条跟随当前活动编辑器。
    pub(super) fn sync_find_bar(&mut self, cx: &mut Context<Self>) {
        if !self.find.open {
            return;
        }
        let current = self.active_editor_entity();
        let same = match (&self.find.target, &current) {
            (Some(old), Some(new)) => old.entity_id() == new.entity_id(),
            _ => false,
        };
        if same {
            return;
        }
        if let Some(old) = self.find.target.take() {
            old.update(cx, |state, cx| state.close_search(cx));
        }
        self.find.target = current.clone();
        let Some(editor) = current else {
            self.find.open = false;
            self.find.replace_open = false;
            return;
        };
        let query = self.find_query.read(cx).value().to_string();
        if !query.is_empty() {
            self.apply_find_to(editor, cx);
        }
    }

    pub(super) fn search_hit_open(
        &mut self,
        path: PathBuf,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search.remote && self.remote.session.is_some() {
            let relative = path.to_string_lossy().replace('\\', "/");
            self.open_remote_file_at(relative, line, cx);
            return;
        }
        self.jump_to_location(path, line, window, cx);
    }

    /// 编辑器内查找条（Ctrl+F / Ctrl+H）：查找输入 + 选项 + 替换行，操作直接驱动活动编辑器搜索会话。
    pub(super) fn render_find_bar(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if !self.find.open {
            return div().into_any_element();
        }
        let target_editor = self.find.target.clone();
        let (count, has_match) = match &target_editor {
            Some(editor) => {
                let session = editor.read(cx).search_session();
                let label = session.matcher.label();
                (label, !session.matcher.is_empty())
            }
            None => ("0/0".to_owned(), false),
        };
        let case = self.find.case_sensitive;
        let word = self.find.whole_word;
        let replace_open = self.find.replace_open;

        let case_btn = div()
            .id("find-case")
            .flex()
            .items_center()
            .justify_center()
            .size(px(22.))
            .rounded(px(5.))
            .cursor_pointer()
            .text_color(if case { p.accent_text } else { p.fg_muted })
            .when(case, |el| el.bg(p.accent_soft))
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .tooltip(|window, cx| Tooltip::new("区分大小写").build(window, cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.find.case_sensitive = !this.find.case_sensitive;
                this.apply_find(cx);
            }))
            .child(Icon::new(IconName::CaseSensitive).with_size(px(15.)));
        let word_btn = div()
            .id("find-word")
            .flex()
            .items_center()
            .justify_center()
            .size(px(22.))
            .rounded(px(5.))
            .cursor_pointer()
            .text_color(if word { p.accent_text } else { p.fg_muted })
            .when(word, |el| el.bg(p.accent_soft))
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .tooltip(|window, cx| Tooltip::new("全词匹配").build(window, cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.find.whole_word = !this.find.whole_word;
                this.apply_find(cx);
            }))
            .child(Icon::new(IconName::WholeWord).with_size(px(15.)));
        let replace_btn = div()
            .id("find-replace-toggle")
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded(px(5.))
            .cursor_pointer()
            .text_color(if replace_open {
                p.accent_text
            } else {
                p.fg_muted
            })
            .when(replace_open, |el| el.bg(p.accent_soft))
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .tooltip(|window, cx| Tooltip::new("切换替换").build(window, cx))
            .on_click(cx.listener(|this, _, window, cx| {
                this.find.replace_open = !this.find.replace_open;
                let open = this.find.replace_open;
                if open {
                    this.find_replace.update(cx, |state, cx| {
                        state.focus(window, cx);
                        state.select_all(window, cx);
                    });
                } else {
                    this.find_query.update(cx, |state, cx| {
                        state.focus(window, cx);
                        state.select_all(window, cx);
                    });
                }
                cx.notify();
            }))
            .child(Icon::new(IconName::Replace).with_size(px(14.)));
        let prev_btn = div()
            .id("find-prev")
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded(px(5.))
            .when(has_match, |el| el.cursor_pointer())
            .when(!has_match, |el| el.opacity(0.45))
            .text_color(p.fg_muted)
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .tooltip(|window, cx| Tooltip::new("上一个匹配项 (Shift+Enter)").build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                if has_match {
                    this.find_step(-1, cx);
                }
            }))
            .child(Icon::new(IconName::ChevronLeft).with_size(px(14.)));
        let next_btn = div()
            .id("find-next")
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded(px(5.))
            .when(has_match, |el| el.cursor_pointer())
            .when(!has_match, |el| el.opacity(0.45))
            .text_color(p.fg_muted)
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .tooltip(|window, cx| Tooltip::new("下一个匹配项 (Enter)").build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                if has_match {
                    this.find_step(1, cx);
                }
            }))
            .child(Icon::new(IconName::ChevronRight).with_size(px(14.)));
        let close_btn = div()
            .id("find-close")
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded(px(5.))
            .cursor_pointer()
            .text_color(p.fg_muted)
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .tooltip(|window, cx| Tooltip::new("关闭查找 (Esc)").build(window, cx))
            .on_click(cx.listener(|this, _, window, cx| this.close_find_bar(window, cx)))
            .child(Icon::new(IconName::Close).with_size(px(14.)));

        let query_input = div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .gap(px(2.))
            .h(px(26.))
            .pl(px(10.))
            .pr(px(4.))
            .rounded(px(5.))
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(
                Input::new(&self.find_query)
                    .appearance(false)
                    .flex_1()
                    .min_w(px(0.))
                    .px(px(0.)),
            )
            .child(case_btn)
            .child(word_btn);

        let mut bar = div()
            .id("find-bar")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(4.))
            .px(px(10.))
            .py(px(6.))
            .bg(p.surface)
            .border_b_1()
            .border_color(p.border)
            .on_action(cx.listener(|this, _: &InputEscape, window, cx| {
                this.close_find_bar(window, cx);
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(query_input)
                    .child(replace_btn)
                    .child(prev_btn)
                    .child(next_btn)
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(42.))
                            .text_center()
                            .text_size(ui_px(12.))
                            .text_color(p.fg_muted)
                            .child(count),
                    )
                    .child(close_btn),
            );
        if replace_open {
            bar = bar.child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w(px(0.))
                            .items_center()
                            .h(px(26.))
                            .px(px(10.))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .child(
                                Input::new(&self.find_replace)
                                    .appearance(false)
                                    .flex_1()
                                    .min_w(px(0.))
                                    .px(px(0.)),
                            ),
                    )
                    .child(
                        div()
                            .id("find-replace-one")
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(24.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface2)
                            .text_size(ui_px(11.))
                            .text_color(p.fg2)
                            .when(has_match, |el| el.cursor_pointer())
                            .when(!has_match, |el| el.opacity(0.45))
                            .hover(move |style| style.bg(p.hover).text_color(p.fg))
                            .tooltip(|window, cx| Tooltip::new("替换当前匹配项").build(window, cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if has_match {
                                    this.find_replace_one(window, cx);
                                }
                            }))
                            .child("替换"),
                    )
                    .child(
                        div()
                            .id("find-replace-all")
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(24.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface2)
                            .text_size(ui_px(11.))
                            .text_color(p.fg2)
                            .when(has_match, |el| el.cursor_pointer())
                            .when(!has_match, |el| el.opacity(0.45))
                            .hover(move |style| style.bg(p.hover).text_color(p.fg))
                            .tooltip(|window, cx| Tooltip::new("全部替换").build(window, cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if has_match {
                                    this.find_replace_all(window, cx);
                                }
                            }))
                            .child("全部替换"),
                    ),
            );
        }
        let _ = window;
        bar.into_any_element()
    }

    /// 搜索面板输入框：自绘边框容器包住无边框输入，边框比默认输入框更清晰、高度 32px。
    pub(super) fn search_field(&self, input: &Entity<InputState>, p: Palette) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .w_full()
            .h(px(30.))
            .px(px(2.))
            .rounded(px(5.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            // 左右内边距由内部输入框控制，外层容器不再额外留白
            .child(Input::new(input).appearance(false).w_full().px(px(6.)))
    }

    /// 搜索选项开关（Aa 区分大小写 / ab 全词匹配 / .* 正则），带悬停气泡。
    pub(super) fn search_toggle(
        &self,
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        active: bool,
        cx: &mut Context<Self>,
        on_toggle: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let p = self.palette();
        div()
            .id(id)
            .min_w(px(20.))
            .h(px(22.))
            .px(px(4.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.))
            .cursor_pointer()
            .text_size(ui_px(11.))
            .bg(if active {
                p.tint
            } else {
                gpui::transparent_black()
            })
            .text_color(if active { p.accent_text } else { p.fg_muted })
            .font_weight(FontWeight::BOLD)
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| on_toggle(this, cx)))
            .child(label)
    }

    /// 结果列表上方的小图标按钮（清除 / 树形 / 折叠），带悬停气泡。
    pub(super) fn search_tool(
        &self,
        id: &'static str,
        icon: IconName,
        tip: &'static str,
        active: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let p = self.palette();
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded(px(5.))
            .cursor_pointer()
            .text_color(if active { p.accent_text } else { p.fg2 })
            .when(active, |this| this.bg(p.tint))
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(Icon::new(icon).with_size(px(14.)))
    }

    /// 面板内的小按钮（搜索 / 取消 / 全部替换）。
    pub(super) fn search_button(
        &self,
        id: &'static str,
        label: gpui::AnyElement,
        primary: bool,
        p: Palette,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .h(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .px(px(10.))
            .rounded(px(5.))
            .cursor_pointer()
            .text_size(ui_px(12.))
            .bg(if primary { p.accent } else { p.surface2 })
            .text_color(if primary { gpui::white() } else { p.fg })
            .hover(move |style| style.bg(if primary { p.accent } else { p.hover }))
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(label)
    }

    /// 分组标题右侧的命中数徽标（圆角胶囊）。
    pub(super) fn search_count_badge(&self, count: usize, p: Palette) -> gpui::Div {
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .min_w(px(16.))
            .h(px(16.))
            .px(px(5.))
            .rounded(px(8.))
            .bg(p.surface2)
            .text_size(ui_px(10.))
            .text_color(p.fg_muted)
            .child(count.to_string())
    }

    /// 单条搜索结果：单行代码，命中字符用查找底色高亮。
    pub(super) fn search_hit_row(
        &self,
        index: usize,
        relative: String,
        indent: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let Some(hit) = self.search.hits.get(index) else {
            return div().id(("search-hit", index));
        };
        let path = hit.path.clone();
        let line = hit.line_number;
        let raw = hit.line.as_str();
        let trimmed = raw.trim();
        let lead = raw.len() - raw.trim_start().len();
        let tail = raw.trim_end().len();
        let text = trimmed.to_owned();
        let highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = hit
            .ranges
            .iter()
            .filter_map(|range| {
                let start = range.start.max(lead);
                let end = range.end.min(tail);
                if start < end {
                    let style = HighlightStyle {
                        background_color: Some(p.find_bg),
                        color: Some(p.fg),
                        ..Default::default()
                    };
                    Some(((start - lead)..(end - lead), style))
                } else {
                    None
                }
            })
            .collect();
        let tip: SharedString = format!(
            "{relative}:{line}

{text}"
        )
        .into();
        let mono: SharedString = editor_font_family_from_app(&self.settings, cx).into();
        div()
            .id(("search-hit", index))
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(14. + indent))
            .pr(px(3.))
            .py(px(3.))
            .cursor_pointer()
            .hover(move |style| style.bg(p.hover).text_color(p.fg))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.search_hit_open(path.clone(), line as usize - 1, window, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .font_family(mono)
                    .text_size(ui_px(11.))
                    .text_color(p.fg2)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(StyledText::new(text).with_highlights(highlights)),
            )
    }

    /// 结果在工作区内的相对路径（远端工作区直接用远端路径）。
    pub(super) fn search_relative_path(&self, path: &Path) -> String {
        if self.search.remote || self.remote.session.is_some() {
            path.to_string_lossy().replace('\\', "/")
        } else {
            self.workspace
                .root()
                .map(|root| crate::workspace::relative_path(root, path))
                .unwrap_or_else(|| path.display().to_string())
        }
    }

    pub(super) fn render_search_panel(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .px(px(4.))
            .pt(px(2.))
            .pb(px(6.))
            .gap(px(4.));

        // 查找 / 替换输入框：常规高度并带边框
        panel = panel.child(self.search_field(&self.search_query, p));
        panel = panel.child(self.search_field(&self.search_replace, p));

        // 选项行：带悬停气泡的开关
        let case = self.search.case_sensitive;
        let regex = self.search.regex;
        let word = self.search.whole_word;
        let options = h_flex()
            .gap(px(4.))
            .items_center()
            .text_size(ui_px(11.))
            .child(self.search_toggle(
                "search-case",
                "Aa",
                "区分大小写",
                case,
                cx,
                |this, cx| {
                    this.search.case_sensitive = !this.search.case_sensitive;
                    cx.notify();
                },
            ))
            .child(
                self.search_toggle("search-word", "ab", "全词匹配", word, cx, |this, cx| {
                    this.search.whole_word = !this.search.whole_word;
                    cx.notify();
                }),
            )
            .child(self.search_toggle(
                "search-regex",
                ".*",
                "正则表达式",
                regex,
                cx,
                |this, cx| {
                    this.search.regex = !this.search.regex;
                    cx.notify();
                },
            ));
        panel = panel.child(options);

        // 操作行：搜索（进行中显示 loading）/ 取消 / 全部替换（需确认）
        let searching = self.search.searching;
        let frame = SEARCH_SPINNER_FRAMES[self.search.spinner];
        let run_label = if searching {
            h_flex()
                .gap(px(6.))
                .text_color(gpui::white())
                .child(frame)
                .child("搜索中")
                .into_any_element()
        } else {
            "搜索".to_owned().into_any_element()
        };
        let mut actions = h_flex().gap(px(6.)).items_center().child(
            div()
                .id("search-run")
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .px(px(12.))
                .rounded(px(5.))
                .text_size(ui_px(12.))
                .bg(p.accent)
                .text_color(gpui::white())
                .when(searching, |this| this.opacity(0.75))
                .when(!searching, |this| this.cursor_pointer())
                .hover(move |style| {
                    if searching {
                        style
                    } else {
                        style.bg(p.accent).opacity(0.9)
                    }
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.search.searching {
                        return;
                    }
                    this.run_search(cx);
                }))
                .child(run_label),
        );
        if searching {
            actions = actions.child(self.search_button(
                "search-cancel",
                "取消".to_owned().into_any_element(),
                false,
                p,
                cx,
                |this, cx| this.cancel_search(cx),
            ));
        }
        actions = actions.child(self.search_button(
            "search-replace-all",
            "全部替换".to_owned().into_any_element(),
            false,
            p,
            cx,
            |this, cx| this.request_replace_all(cx),
        ));
        panel = panel.child(actions);

        // 包含 / 排除文件（可展开）
        let more_open = self.search.more;
        panel = panel.child(
            div()
                .id("search-more")
                .flex()
                .items_center()
                .gap(px(4.))
                .cursor_pointer()
                .text_size(ui_px(11.))
                .text_color(p.fg_muted)
                .hover(move |style| style.text_color(p.fg))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.search.more = !this.search.more;
                    cx.notify();
                }))
                .child(
                    Icon::new(if more_open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .with_size(px(12.)),
                )
                .child("包含与排除的文件"),
        );
        if self.search.more {
            panel = panel
                .child(self.search_field(&self.search_include, p))
                .child(self.search_field(&self.search_exclude, p));
        }

        // 结果统计 + 工具（清除 / 树形 / 全部折叠）
        let result_count = self.search.hits.len();
        let file_count = self
            .search
            .hits
            .iter()
            .map(|hit| &hit.path)
            .collect::<std::collections::HashSet<_>>()
            .len();
        let tree = self.search.tree;
        let name_count = self.search.name_hits.len();
        let summary = match (result_count, name_count) {
            (0, 0) => "无结果".to_owned(),
            (0, _) => format!("{name_count} 个文件名匹配"),
            (_, 0) => format!("{result_count} 个结果，来自 {file_count} 个文件"),
            (_, _) => {
                format!("{result_count} 个结果，来自 {file_count} 个文件 · {name_count} 个文件名")
            }
        };
        let feedback = self.search.feedback.clone();
        panel = panel.child(
            h_flex()
                .items_center()
                .gap(px(4.))
                .min_h(px(22.))
                .pl(px(4.))
                .text_size(ui_px(11.))
                .text_color(p.fg_muted)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(if let Some(text) = feedback {
                            text
                        } else {
                            summary
                        }),
                )
                .child(self.search_tool(
                    "search-clear",
                    IconName::X,
                    "清除搜索结果",
                    false,
                    cx,
                    |this, cx| {
                        this.search.hits.clear();
                        this.search.name_hits.clear();
                        this.search.feedback = None;
                        this.search.collapsed.clear();
                        cx.notify();
                    },
                ))
                .child(self.search_tool(
                    "search-view",
                    IconName::ListTree,
                    if tree {
                        "以列表查看"
                    } else {
                        "以树形式查看"
                    },
                    tree,
                    cx,
                    |this, cx| {
                        this.search.tree = !this.search.tree;
                        cx.notify();
                    },
                ))
                .child(self.search_tool(
                    "search-collapse",
                    IconName::ChevronUp,
                    "全部折叠",
                    false,
                    cx,
                    |this, cx| {
                        this.search.tree = true;
                        this.search.names_collapsed = true;
                        this.search.collapsed = this
                            .search
                            .hits
                            .iter()
                            .map(|hit| hit.path.clone())
                            .collect();
                        cx.notify();
                    },
                )),
        );

        let mut results = div()
            .id("search-results")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .scrollbar_width(px(0.))
            .pr(px(8.))
            .track_scroll(&self.search_scroll)
            .gap(px(1.));

        // 文件名匹配分组：排在内容结果之前，平铺与树形下都显示
        let names = self.search.name_hits.clone();
        if !names.is_empty() {
            let open = !self.search.names_collapsed;
            results = results.child(
                div()
                    .id("search-names")
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .pl(px(4.))
                    .pr(px(6.))
                    .py(px(3.))
                    .min_h(px(24.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_size(ui_px(12.))
                    .text_color(p.fg)
                    .hover(move |style| style.bg(p.hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.search.names_collapsed = !this.search.names_collapsed;
                        cx.notify();
                    }))
                    .child(
                        Icon::new(if open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .with_size(px(12.))
                        .text_color(p.fg_muted),
                    )
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("文件名匹配"))
                    .child(div().flex_1())
                    .child(self.search_count_badge(names.len(), p)),
            );
            if open {
                for path in names {
                    let relative = self.search_relative_path(&path);
                    let (dir, file) = match relative.rfind('/') {
                        Some(at) => (&relative[..at + 1], &relative[at + 1..]),
                        None => ("", relative.as_str()),
                    };
                    let open_path = path.clone();
                    let open_file = file.to_owned();
                    let name_tip: SharedString = relative.clone().into();
                    results = results.child(
                        div()
                            .id(SharedString::from(format!("search-name-{relative}")))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .pl(px(20.))
                            .ml(px(14.))
                            // 「文件名匹配」分组的子项：左侧竖线表示层级
                            .border_l_1()
                            .border_color(p.border)
                            .pr(px(6.))
                            .py(px(2.))
                            .min_h(px(22.))
                            .cursor_pointer()
                            .text_size(ui_px(12.))
                            .hover(move |style| style.bg(p.hover))
                            .tooltip(move |window, cx| {
                                Tooltip::new(name_tip.clone()).build(window, cx)
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.search_hit_open(open_path.clone(), 0, window, cx);
                            }))
                            .child(file_type_icon(open_file.as_ref()))
                            .child(
                                div()
                                    .flex_none()
                                    .max_w(px(150.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(open_file),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_size(ui_px(11.))
                                    .text_color(p.fg_muted)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(dir.to_owned()),
                            ),
                    );
                }
            }
        }

        if !tree {
            for index in 0..self.search.hits.len() {
                let relative = self.search_relative_path(&self.search.hits[index].path);
                results = results.child(self.search_hit_row(index, relative, 0., p, cx));
            }
            return panel
                .child(self.search_results_scrollbar(results))
                .into_any_element();
        }

        // 树形：按文件分组，组可折叠
        let mut files: Vec<PathBuf> = Vec::new();
        for hit in &self.search.hits {
            if !files.contains(&hit.path) {
                files.push(hit.path.clone());
            }
        }
        for file in files {
            let relative = self.search_relative_path(&file);
            let (dir, fname) = match relative.rfind('/') {
                Some(at) => (relative[..at].to_owned(), relative[at + 1..].to_owned()),
                None => (String::new(), relative.clone()),
            };
            let count = self
                .search
                .hits
                .iter()
                .filter(|hit| hit.path == file)
                .count();
            let open = !self.search.collapsed.contains(&file);
            let toggle_file = file.clone();
            let file_tip: SharedString = relative.clone().into();
            results = results.child(
                div()
                    .id(SharedString::from(format!("search-file-{relative}")))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .pl(px(4.))
                    .pr(px(6.))
                    .py(px(3.))
                    .min_h(px(24.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_size(ui_px(12.))
                    .text_color(p.fg)
                    .hover(move |style| style.bg(p.hover))
                    .tooltip(move |window, cx| Tooltip::new(file_tip.clone()).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.search.collapsed.remove(&toggle_file) {
                            this.search.collapsed.insert(toggle_file.clone());
                        }
                        cx.notify();
                    }))
                    .child(
                        Icon::new(if open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .with_size(px(12.))
                        .text_color(p.fg_muted),
                    )
                    .child(file_type_icon(fname.as_ref()))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(150.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(fname),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(ui_px(11.))
                            .text_color(p.fg_muted)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(dir),
                    )
                    .child(self.search_count_badge(count, p)),
            );
            if !open {
                continue;
            }
            for (index, hit) in self.search.hits.iter().enumerate() {
                if hit.path != file {
                    continue;
                }
                results = results.child(self.search_hit_row(index, relative.clone(), 28., p, cx));
            }
        }
        panel
            .child(self.search_results_scrollbar(results))
            .into_any_element()
    }

    /// 搜索结果滚动容器：内容区滚动，并叠加侧栏悬停显示的自绘滚动条。
    pub(super) fn search_results_scrollbar(&self, results: impl IntoElement) -> impl IntoElement {
        let p = self.palette();
        let side_hovered = self.side_hovered;
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(results)
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .w(px(8.))
                    .child(
                        gpui_component::scroll::Scrollbar::vertical(&self.search_scroll)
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
}

impl AppShell {
    /// 编辑器内查找条输入框订阅：实时匹配、回车切换/替换。
    pub(super) fn subscribe_search_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find_sub = cx.subscribe(
            &self.find_query,
            |this: &mut Self, _, event: &InputEvent, cx| match event {
                InputEvent::Change => this.apply_find(cx),
                InputEvent::PressEnter { shift, .. } => {
                    this.find_step(if *shift { -1 } else { 1 }, cx);
                }
                _ => {}
            },
        );
        self.subscriptions.push(find_sub);
        let find_replace_sub = cx.subscribe_in(
            &self.find_replace,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.find_replace_one(window, cx);
                }
            },
        );
        self.subscriptions.push(find_replace_sub);
    }
}
