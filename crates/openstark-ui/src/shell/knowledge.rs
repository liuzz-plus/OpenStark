use super::*;

/// 知识库面板状态。
pub struct KnowledgeState {
    /// `data/knowledge` 根目录。
    pub root: PathBuf,
    /// 一级知识库列表。
    pub shelves: Vec<Shelf>,
    /// 当前进入的知识库（相对 `root`，`None` 表示一级列表）。
    pub shelf: Option<String>,
    /// 当前知识库内容。
    pub kb: KnowledgeBase,
    /// 当前选中笔记（相对路径）。
    pub selected: Option<String>,
    /// 当前标签筛选。
    pub tag: Option<String>,
    /// 搜索框内容。
    pub search_query: String,
    /// 搜索结果。
    pub search_results: Vec<crate::knowledge::SearchResult>,
    /// 是否正在搜索（保留状态位，搜索在后台进行）。
    #[allow(dead_code)]
    pub searching: bool,
}

impl AppShell {
    /// 当前知识库下的笔记绝对路径。
    pub fn knowledge_note_path(&self, relative: &str) -> PathBuf {
        self.knowledge.note_path(relative)
    }

    pub(super) fn open_knowledge_shelf(
        &mut self,
        relative: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.knowledge.shelf = Some(relative);
        self.knowledge.tag = None;
        self.knowledge.selected = None;
        self.knowledge.search_query.clear();
        self.knowledge.search_results.clear();
        self.knowledge.reload();
        self.knowledge_search_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        cx.notify();
    }

    pub(super) fn open_knowledge_note(
        &mut self,
        relative: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.knowledge.note_path(&relative);
        self.knowledge.selected = Some(relative);
        if path.is_file() {
            self.open_preview_for_path(path, PreviewKind::Markdown, window, cx);
        } else {
            self.show_toast("笔记不存在");
            cx.notify();
        }
    }

    /// 在编辑器标签中打开知识库笔记（复用 Markdown 编辑与高亮）。
    pub(super) fn edit_knowledge_note(
        &mut self,
        relative: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.knowledge.note_path(&relative);
        self.knowledge.selected = Some(relative);
        if path.is_file() {
            self.open_file(path, window, cx);
        } else {
            self.show_toast("笔记不存在");
            cx.notify();
        }
    }

    pub(super) fn prompt_knowledge_new_note(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.knowledge.shelf.is_none() {
            self.open_knowledge_shelf(String::new(), window, cx);
        }
        self.open_prompt(
            "新建笔记（标题）",
            "如 订单超时关闭方案",
            "",
            PromptAction::KnowledgeNewNote,
            window,
            cx,
        );
    }

    pub(super) fn prompt_knowledge_rename_note(
        &mut self,
        relative: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = relative
            .rsplit('/')
            .next()
            .unwrap_or(&relative)
            .trim_end_matches(".md")
            .to_owned();
        let initial = current.clone();
        self.open_prompt(
            "重命名笔记",
            "新标题",
            &initial,
            PromptAction::KnowledgeRenameNote(relative),
            window,
            cx,
        );
    }

    pub(super) fn delete_knowledge_note(
        &mut self,
        relative: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.knowledge.note_path(&relative);
        let rx = window.prompt(
            gpui::PromptLevel::Warning,
            "删除笔记？",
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
                    match shell.knowledge.kb.delete_note(&relative) {
                        Ok(()) => {
                            for tab in &mut shell.tabs {
                                if tab.path.as_deref() == Some(path.as_path()) {
                                    tab.title = format!("{}（已删除）", tab.title);
                                }
                            }
                            shell.knowledge.reload();
                        }
                        Err(err) => shell.show_toast(format!("删除失败：{err}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// 选择目录并把 `data/knowledge/` 备份到该目录下的时间戳子目录。
    pub(super) fn backup_knowledge_dialog(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择知识库备份位置".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(parent) = paths.into_iter().next()
            {
                let _ = this.update(cx, |shell, cx| {
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|duration| duration.as_secs())
                        .unwrap_or(0);
                    let dest = parent.join(format!("OpenStark-knowledge-backup-{stamp}"));
                    match crate::knowledge::backup_knowledge(&shell.knowledge.root, &dest) {
                        Ok(()) => {
                            shell.settings.knowledge.last_backup =
                                dest.to_string_lossy().into_owned();
                            shell.settings.knowledge.last_backup_at = stamp as i64;
                            shell.persist_settings();
                        }
                        Err(err) => shell.show_toast(format!("备份失败：{err}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn render_knowledge_panel(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .px(px(8.))
            .pt(px(4.))
            .pb(px(8.))
            .gap(px(4.))
            .text_size(ui_px(12.));

        if self.knowledge.shelf.is_none() {
            body = body.child(
                div()
                    .text_size(ui_px(11.))
                    .text_color(p.fg_muted)
                    .child("全部知识库"),
            );
            for (index, shelf) in self.knowledge.shelves.clone().into_iter().enumerate() {
                let relative = shelf.relative.clone();
                body = body.child(
                    div()
                        .id(("kb-shelf", index))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(5.))
                        .text_color(p.fg2)
                        .cursor_pointer()
                        .hover(move |style| style.bg(p.hover).text_color(p.fg))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_knowledge_shelf(relative.clone(), window, cx);
                        }))
                        .child(
                            Icon::new(IconName::BookOpen)
                                .with_size(px(15.))
                                .text_color(p.accent_text),
                        )
                        .child(div().flex_1().child(shelf.name.clone()))
                        .child(
                            div()
                                .text_size(ui_px(11.))
                                .text_color(p.fg_muted)
                                .child(format!("{} 篇", shelf.note_count)),
                        )
                        .child(Icon::new(IconName::ChevronRight).with_size(px(12.))),
                );
            }
            body = body
                .child(
                    div()
                        .id("kb-new-note")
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
                            this.prompt_knowledge_new_note(window, cx);
                        }))
                        .child("＋ 新建笔记"),
                )
                .child(
                    div()
                        .id("kb-backup")
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .py(px(6.))
                        .rounded(px(5.))
                        .bg(p.surface2)
                        .cursor_pointer()
                        .hover(move |style| style.bg(p.hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.backup_knowledge_dialog(cx);
                        }))
                        .child("备份知识库…"),
                );
            return body;
        }

        let note_count = self.knowledge.kb.notes.len();
        body = body
            .child(
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .child(
                        div()
                            .id("kb-back")
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .px(px(6.))
                            .py(px(3.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .text_color(p.accent_text)
                            .hover(move |style| style.bg(p.hover))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.knowledge.shelf = None;
                                this.knowledge.tag = None;
                                this.knowledge.selected = None;
                                this.knowledge.search_query.clear();
                                this.knowledge.search_results.clear();
                                this.knowledge.shelves =
                                    crate::knowledge::list_shelves(&this.knowledge.root);
                                this.knowledge_search_input.update(cx, |state, cx| {
                                    state.set_value("", window, cx);
                                });
                                cx.notify();
                            }))
                            .child(Icon::new(IconName::ArrowLeft).with_size(px(12.)))
                            .child("返回知识库"),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(ui_px(11.))
                            .text_color(p.fg_muted)
                            .child(format!("{note_count} 篇")),
                    ),
            )
            .child(Input::new(&self.knowledge_search_input).small().w_full())
            .child(
                div()
                    .id("kb-backup-shelf")
                    .flex()
                    .items_center()
                    .justify_center()
                    .py(px(4.))
                    .rounded(px(5.))
                    .bg(p.surface2)
                    .text_size(ui_px(11.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.backup_knowledge_dialog(cx);
                    }))
                    .child("备份知识库…"),
            );

        let searching = !self.knowledge.search_query.trim().is_empty();
        if searching {
            let mut results = div()
                .id("kb-search-results")
                .flex()
                .flex_col()
                .gap(px(2.))
                .max_h(px(200.))
                .overflow_y_scroll();
            if self.knowledge.search_results.is_empty() {
                results = results.child(
                    div()
                        .px(px(6.))
                        .py(px(4.))
                        .text_color(p.fg_muted)
                        .child("没有匹配的笔记"),
                );
            }
            for (index, result) in self
                .knowledge
                .search_results
                .clone()
                .into_iter()
                .enumerate()
            {
                let relative = result.relative.clone();
                results = results.child(
                    div()
                        .id(("kb-search-result", index))
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .px(px(6.))
                        .py(px(4.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .hover(move |style| style.bg(p.hover))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_knowledge_note(relative.clone(), window, cx);
                        }))
                        .child(div().child(result.title.clone()))
                        .when_some(result.lines.first().cloned(), |this, line| {
                            this.child(
                                div()
                                    .text_size(ui_px(11.))
                                    .text_color(p.fg_muted)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(format!("{}: {}", line.0, line.1)),
                            )
                        }),
                );
            }
            body = body.child(results);
        } else {
            let notes: Vec<crate::knowledge::Note> = match &self.knowledge.tag {
                Some(tag) => self
                    .knowledge
                    .kb
                    .notes_with_tag(tag)
                    .into_iter()
                    .cloned()
                    .collect(),
                None => self.knowledge.kb.notes.clone(),
            };
            let active_tag = self.knowledge.tag.clone();
            let mut list = div()
                .id("kb-notes")
                .flex()
                .flex_col()
                .gap(px(1.))
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll();
            if notes.is_empty() {
                list = list.child(
                    div()
                        .px(px(6.))
                        .py(px(4.))
                        .text_color(p.fg_muted)
                        .child("还没有笔记，点击右上角 ＋ 新建"),
                );
            }
            for (index, note) in notes.into_iter().enumerate() {
                let relative = note.relative.clone();
                let relative_click = relative.clone();
                let relative_edit = relative.clone();
                let relative_rename = relative.clone();
                let relative_delete = relative.clone();
                let selected = self.knowledge.selected.as_deref() == Some(relative.as_str());
                list = list.child(
                    div()
                        .id(("kb-note", index))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(6.))
                        .py(px(4.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .when(selected, |this| this.bg(p.row_selected).text_color(p.fg))
                        .hover(move |style| style.bg(p.hover))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_knowledge_note(relative_click.clone(), window, cx);
                        }))
                        .child(Icon::new(IconName::FileText).with_size(px(13.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(note.title.clone()),
                        )
                        .child(tool_button(
                            SharedString::from(format!("kb-edit-{index}")),
                            IconName::SquarePen,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.edit_knowledge_note(relative_edit.clone(), window, cx);
                            }),
                        ))
                        .child(tool_button(
                            SharedString::from(format!("kb-rename-{index}")),
                            IconName::Pencil,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.prompt_knowledge_rename_note(
                                    relative_rename.clone(),
                                    window,
                                    cx,
                                );
                            }),
                        ))
                        .child(tool_button(
                            SharedString::from(format!("kb-delete-{index}")),
                            IconName::Trash,
                            p,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.delete_knowledge_note(relative_delete.clone(), window, cx);
                            }),
                        )),
                );
            }
            body = body.child(list);

            if !self.knowledge.kb.tag_index.is_empty() {
                body = body.child(
                    div()
                        .text_size(ui_px(11.))
                        .text_color(p.fg_muted)
                        .child("标签"),
                );
                let mut tags = h_flex().gap(px(4.)).flex_wrap();
                for (index, tag) in self.knowledge.kb.tag_index.keys().cloned().enumerate() {
                    let tag_click = tag.clone();
                    let active = active_tag.as_deref() == Some(tag.as_str());
                    tags = tags.child(
                        div()
                            .id(("kb-tag", index))
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(5.))
                            .text_size(ui_px(11.))
                            .cursor_pointer()
                            .bg(if active { p.surface } else { p.surface2 })
                            .text_color(if active { p.fg } else { p.fg_muted })
                            .when(active, |this| this.font_weight(FontWeight::SEMIBOLD))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.knowledge.tag.as_deref() == Some(tag_click.as_str()) {
                                    this.knowledge.tag = None;
                                } else {
                                    this.knowledge.tag = Some(tag_click.clone());
                                }
                                cx.notify();
                            }))
                            .child(format!("#{tag}")),
                    );
                }
                body = body.child(tags);
            }

            let backlinks = self
                .knowledge
                .selected
                .as_deref()
                .and_then(|relative| self.knowledge.kb.find(relative))
                .map(|note| self.knowledge.kb.backlinks_for(note))
                .unwrap_or_default();
            if !backlinks.is_empty() {
                body = body.child(
                    div()
                        .text_size(ui_px(11.))
                        .text_color(p.fg_muted)
                        .child("反向链接"),
                );
                let mut list = div().flex().flex_col().gap(px(1.));
                for (index, link) in backlinks.into_iter().enumerate() {
                    let relative = link.from_relative.clone();
                    list = list.child(
                        div()
                            .id(("kb-backlink", index))
                            .px(px(6.))
                            .py(px(3.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .text_color(p.accent_text)
                            .hover(move |style| style.bg(p.hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_knowledge_note(relative.clone(), window, cx);
                            }))
                            .child(link.from.clone()),
                    );
                }
                body = body.child(list);
            }
        }
        body
    }

    /// 处理预览页点击的双链：打开已有笔记，不存在时在当前知识库根目录创建并打开。
    pub(super) fn sync_preview_wikilinks(&mut self, cx: &mut Context<Self>) -> bool {
        let targets: Vec<String> = self
            .tabs
            .iter()
            .flat_map(|tab| {
                let mut targets = Vec::new();
                if let TabContent::Preview { view, .. } = &tab.content {
                    targets.extend(view.read(cx).take_wikilink_targets());
                }
                if let Some(view) = &tab.md_preview {
                    targets.extend(view.read(cx).take_wikilink_targets());
                }
                targets
            })
            .collect();
        if targets.is_empty() {
            return false;
        }
        for target in targets {
            // 在所有知识库中按标题查找
            let mut found: Option<PathBuf> = None;
            let shelves = crate::knowledge::list_shelves(&self.knowledge.root);
            for shelf in shelves {
                let dir = if shelf.relative.is_empty() {
                    self.knowledge.root.clone()
                } else {
                    self.knowledge.root.join(&shelf.relative)
                };
                let kb = if shelf.relative.is_empty() {
                    crate::knowledge::KnowledgeBase::load_shallow(&dir)
                } else {
                    crate::knowledge::KnowledgeBase::load(&dir)
                };
                if let Some(note) = kb.find_by_title(&target) {
                    found = Some(note.path.clone());
                    break;
                }
            }
            let path = match found {
                Some(path) => path,
                None => {
                    let shelf_root = self.knowledge.shelf_root();
                    let kb = crate::knowledge::KnowledgeBase::load_shallow(&shelf_root);
                    let _ = std::fs::create_dir_all(&shelf_root);
                    match kb.create_note(&target) {
                        Ok(relative) => {
                            let path = shelf_root.join(relative);
                            self.knowledge.reload();
                            path
                        }
                        Err(err) => {
                            self.show_toast(format!("创建笔记失败：{err}"));
                            continue;
                        }
                    }
                }
            };
            self.pending_preview = Some(path);
        }
        cx.notify();
        true
    }

    /// 收集预览页点击的外部链接，在新标签页的浏览器视图中打开。
    pub(super) fn sync_preview_external_links(&mut self, cx: &mut Context<Self>) -> bool {
        let urls: Vec<String> = self
            .tabs
            .iter()
            .flat_map(|tab| {
                let mut urls = Vec::new();
                if let TabContent::Preview { view, .. } = &tab.content {
                    urls.extend(view.read(cx).take_external_urls());
                }
                if let Some(view) = &tab.md_preview {
                    urls.extend(view.read(cx).take_external_urls());
                }
                urls
            })
            .collect();
        if urls.is_empty() {
            return false;
        }
        for url in urls {
            self.open_browser_tab(url, cx);
        }
        true
    }

    /// 在浏览器标签中打开外部链接（已存在同地址标签时切换）。
    pub(super) fn open_browser_tab(&mut self, url: String, cx: &mut Context<Self>) {
        if let Some(index) = self.tabs.iter().position(|tab| {
            matches!(&tab.content, TabContent::Browser { url: existing, .. } if *existing == url)
        }) {
            self.active_tab = index;
            self.sync_preview_visibility(cx);
            cx.notify();
            return;
        }
        let user_data_dir = self
            .data_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("data"))
            .join("cache")
            .join("webview2");
        let dark = self.dark;
        let url_for_view = url.clone();
        let view = cx.new(|_| {
            let view = PreviewView::new_browser(url_for_view, user_data_dir);
            view.set_dark(dark);
            view.set_active(true);
            view
        });
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let title = url
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .to_owned();
        self.tabs.push(Tab {
            id,
            title,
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
            content: TabContent::Browser { view, url },
        });
        self.active_tab = self.tabs.len() - 1;
        self.sync_preview_visibility(cx);
        cx.notify();
    }
}

impl KnowledgeState {
    /// 笔记的绝对路径（相对路径相对于当前知识库目录）。
    pub fn note_path(&self, relative: &str) -> PathBuf {
        match &self.shelf {
            Some(shelf) if !shelf.is_empty() => self.root.join(shelf).join(relative),
            _ => self.root.join(relative),
        }
    }

    /// 当前知识库的绝对根目录。
    pub fn shelf_root(&self) -> PathBuf {
        match &self.shelf {
            Some(shelf) if !shelf.is_empty() => self.root.join(shelf),
            _ => self.root.clone(),
        }
    }

    /// 重新加载当前知识库、标签与搜索结果。
    pub fn reload(&mut self) {
        self.shelves = crate::knowledge::list_shelves(&self.root);
        if let Some(shelf) = self.shelf.clone() {
            let dir = if shelf.is_empty() {
                self.root.clone()
            } else {
                self.root.join(&shelf)
            };
            self.kb = if shelf.is_empty() {
                crate::knowledge::KnowledgeBase::load_shallow(&dir)
            } else {
                crate::knowledge::KnowledgeBase::load(&dir)
            };
            if !self.search_query.trim().is_empty() {
                self.search_results = self.kb.search(&self.search_query);
            }
        }
    }
}

impl AppShell {
    /// 知识库搜索框的输入订阅：实时过滤笔记列表，回车打开首条结果。
    pub(super) fn subscribe_knowledge_inputs(&mut self, cx: &mut Context<Self>) {
        let kb_search_sub = cx.subscribe(
            &self.knowledge_search_input,
            |this: &mut Self, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let query = this.knowledge_search_input.read(cx).value().to_string();
                    this.knowledge.search_query = query.clone();
                    this.knowledge.search_results = if query.trim().is_empty() {
                        Vec::new()
                    } else {
                        this.knowledge.kb.search(&query)
                    };
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    if let Some(result) = this
                        .knowledge
                        .search_results
                        .first()
                        .map(|r| r.relative.clone())
                    {
                        let path = this.knowledge.note_path(&result);
                        this.pending_preview = Some(path);
                        this.knowledge.selected = Some(result);
                        cx.notify();
                    }
                }
                _ => {}
            },
        );
        self.subscriptions.push(kb_search_sub);
    }
}
