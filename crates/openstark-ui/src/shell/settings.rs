use super::*;

impl AppShell {
    /// 打开（或激活）设置标签并定位到指定分类。
    pub(super) fn open_settings_at(&mut self, category: usize, cx: &mut Context<Self>) {
        self.open_settings_tab(cx);
        self.settings_category = category;
        self.settings_scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    pub(super) fn open_settings_tab(&mut self, cx: &mut Context<Self>) {
        self.notifications_open = false;
        // 设置页不依赖文件树：打开时默认收起侧栏，给设置内容让出宽度
        self.side_open = false;
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| matches!(tab.content, TabContent::Settings))
        {
            self.active_tab = index;
            self.sync_preview_visibility(cx);
            cx.notify();
            return;
        }
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab {
            id,
            title: "设置".into(),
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
            content: TabContent::Settings,
        });
        self.active_tab = self.tabs.len() - 1;
        self.sync_preview_visibility(cx);
        cx.notify();
    }

    pub(super) fn apply_editor_settings_to_active(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let settings = self.settings.clone();
        for tab in &self.tabs {
            let state = match &tab.content {
                TabContent::Editor { state, .. } => Some(state),
                TabContent::SplitEditor { left, right, .. } => {
                    let _ = right;
                    Some(left)
                }
                _ => None,
            };
            if let Some(state) = state {
                state.update(cx, |state, cx| {
                    state.set_tab_size(
                        TabSize {
                            tab_size: self.effective_tab_size().max(1),
                            hard_tabs: false,
                        },
                        cx,
                    );
                    state.set_auto_close(settings.editor.auto_close_brackets, window, cx);
                    state.set_smart_indent(settings.editor.smart_indent, window, cx);
                });
            }
        }
    }
}

/// 设置页分类与二级子分类（标签, 图标, 子分类）。
pub(super) const SETTINGS_CATEGORIES: [(&str, IconName, &[&str]); 9] = [
    (
        "外观",
        IconName::Palette,
        &["主题", "界面字体", "资源管理器"],
    ),
    ("编辑器", IconName::Code, &["字体与排版", "编辑行为"]),
    ("语言服务器", IconName::Server, &[]),
    ("终端", IconName::SquareTerminal, &[]),
    ("知识库", IconName::BookOpen, &[]),
    ("快捷键", IconName::Keyboard, &[]),
    ("更新", IconName::Download, &[]),
    ("最近工作区", IconName::FolderOpen, &[]),
    ("关于", IconName::Info, &[]),
];

/// 「更新」分类下标（菜单「检查更新」跳转目标）。
pub(super) const SETTINGS_UPDATES: usize = 6;

/// 「最近工作区」分类下标。
pub(super) const SETTINGS_RECENT: usize = 7;

/// 「关于」分类下标（菜单「关于」跳转目标）。
pub(super) const SETTINGS_ABOUT: usize = 8;

impl AppShell {
    /// 应用内下载安装包到 `data/cache/updates`，完成后在设置页保留结果与打开入口。
    pub(super) fn download_upgrade(&mut self, url: String, cx: &mut Context<Self>) {
        let Some(data_dir) = self.data_dir.clone() else {
            self.show_toast("缺少数据目录，无法下载安装包");
            return;
        };
        if self
            .upgrade_download
            .as_ref()
            .is_some_and(|state| state.running)
        {
            return;
        }
        let urls = upgrade::download_candidates(&url);
        let file_name = urls
            .first()
            .map(|url| url.rsplit('/').next().unwrap_or("OpenStark-x64.msi"))
            .unwrap_or("OpenStark-x64.msi")
            .to_owned();
        // 保存到 cache/updates：不像 data/tmp 那样在启动时被清理
        let dest = data_dir.join("cache").join("updates").join(&file_name);
        self.upgrade_download = Some(UpgradeDownloadState {
            dest: dest.clone(),
            received: 0,
            total: 0,
            running: true,
            outcome: None,
        });
        let dest_bg = dest.clone();
        let (tx, rx) = async_channel::unbounded::<(u64, u64)>();
        let task = cx.background_executor().spawn(async move {
            upgrade::download_with_fallback(&urls, &dest_bg, &|read, total| {
                let _ = tx.try_send((read, total));
            })
            .map(|_| dest_bg)
            .map_err(|err| err.to_string())
        });
        cx.spawn(async move |this, cx| {
            // 边下边读进度；按约 256 KB 或百分比变化节流刷新界面
            let mut last_bucket: Option<(u64, Option<u8>)> = None;
            while let Ok((received, total)) = rx.recv().await {
                let bucket = received / (256 * 1024);
                let pct = upgrade::progress_percent(received, total);
                if last_bucket == Some((bucket, pct)) {
                    continue;
                }
                last_bucket = Some((bucket, pct));
                let _ = this.update(cx, |shell, cx| {
                    if let Some(state) = shell.upgrade_download.as_mut() {
                        state.received = received;
                        state.total = total;
                        cx.notify();
                    }
                });
            }
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(state) = shell.upgrade_download.as_mut() {
                    state.running = false;
                    match &result {
                        Ok(path) => {
                            state.received = state.total.max(state.received);
                            state.outcome = Some(Ok(path.clone()));
                        }
                        Err(err) => state.outcome = Some(Err(err.clone())),
                    }
                }
                if let Err(err) = &result {
                    shell.show_toast(format!("下载安装包失败：{err}"));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_settings(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if let Some((cat, sub)) = self.settings_sub_jump.take() {
            // 跨分类跳转：切到目标分类、展开该分类并选中子项
            self.settings_category = cat;
            self.settings_expanded[cat] = true;
            self.settings_subs[cat] = Some(sub);
        }
        let category = self.settings_category.min(SETTINGS_CATEGORIES.len() - 1);
        let settings = self.settings.clone();

        let mut nav = div()
            .id("settings-nav")
            .flex()
            .flex_col()
            .w(px(196.))
            .flex_shrink_0()
            .min_h(px(0.))
            .overflow_y_scroll()
            .scrollbar_width(px(0.))
            .gap(px(2.))
            .p(px(12.))
            .bg(p.bg)
            .border_r_1()
            .border_color(p.border.opacity(0.7))
            .child(
                div()
                    .px(px(10.))
                    .pb(px(8.))
                    .text_size(ui_px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg)
                    .child("设置"),
            );
        for (index, (label, icon, subs)) in SETTINGS_CATEGORIES.into_iter().enumerate() {
            let active = index == category;
            nav = nav.child(
                div()
                    .id(("settings-category", index))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(5.))
                    .text_size(ui_px(12.))
                    .cursor_pointer()
                    .when(active, |this| {
                        this.bg(p.tint)
                            .text_color(p.accent_text)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |this| this.text_color(p.fg2))
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // 点击当前分类：切换其子项展开/收起；点击其它分类：切换当前分类并展开
                        if this.settings_category == index {
                            this.settings_expanded[index] = !this.settings_expanded[index];
                        } else {
                            this.settings_category = index;
                            this.settings_expanded[index] = true;
                        }
                        if !subs.is_empty() && this.settings_subs[index].is_none() {
                            this.settings_subs[index] = Some(0);
                        }
                        cx.notify();
                    }))
                    .child(Icon::new(icon).with_size(px(14.)))
                    .child(label)
                    .when(!subs.is_empty(), |this| {
                        this.child(div().flex_1()).child(
                            Icon::new(if self.settings_expanded[index] {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .with_size(px(12.)),
                        )
                    }),
            );
            // 二级分类：任一已展开的分类都显示子项（可多个分类同时展开）
            if self.settings_expanded[index] && !subs.is_empty() {
                let mut sub_nav = div()
                    .id(("settings-sub-nav", index))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .pl(px(26.))
                    .pb(px(4.));
                for (sub, sub_label) in subs.iter().enumerate() {
                    let sub_active = index == category && self.settings_subs[index] == Some(sub);
                    sub_nav = sub_nav.child(
                        div()
                            .id(SharedString::from(format!("settings-sub-{index}-{sub}")))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(5.))
                            .text_size(ui_px(12.))
                            .cursor_pointer()
                            .text_color(if sub_active { p.fg } else { p.fg_muted })
                            .when(sub_active, |this| this.bg(p.surface2))
                            .hover(move |style| style.bg(p.hover).text_color(p.fg))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // 点击任意分类的子项：切换到该分类并定位该子分类
                                this.settings_sub_jump = Some((index, sub));
                                cx.notify();
                            }))
                            .child(*sub_label),
                    );
                }
                nav = nav.child(sub_nav);
            }
        }

        let subs = SETTINGS_CATEGORIES[category].2;
        let selected_sub = self
            .settings_subs
            .get(category)
            .copied()
            .flatten()
            .filter(|sub| *sub < subs.len());
        let mut body = div()
            .id("settings-body")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&self.settings_scroll)
            .px(px(28.))
            .pt(px(20.))
            .pb(px(40.))
            .gap(px(16.))
            .bg(p.bg)
            .child(
                div()
                    .max_w(px(920.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(ui_px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(SETTINGS_CATEGORIES[category].0),
                    )
                    .when_some(selected_sub, |this, sub| {
                        this.child(
                            div()
                                .text_size(ui_px(12.))
                                .text_color(p.fg_muted)
                                .child(subs[sub]),
                        )
                    }),
            );

        let mut groups: Vec<gpui::AnyElement> = Vec::new();

        match category {
            0 => {
                let mut group = settings_group("主题", p);
                let mut options = h_flex()
                    .gap(px(4.))
                    .p(px(2.))
                    .rounded(px(5.))
                    .bg(p.surface2);
                for pref in ThemePreference::ALL {
                    let active = settings.appearance.theme == pref;
                    options = options.child(
                        div()
                            .id(SharedString::from(format!("theme-{pref:?}")))
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(5.))
                            .text_size(ui_px(12.))
                            .cursor_pointer()
                            .bg(if active { p.surface } else { p.surface2 })
                            .text_color(if active { p.fg } else { p.fg_muted })
                            .when(active, |this| this.font_weight(FontWeight::SEMIBOLD))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_theme_preference(pref, cx);
                            }))
                            .child(pref.label()),
                    );
                }
                group = group.child(settings_row(
                    "颜色模式",
                    "跟随 Windows 深浅色设置",
                    options.into_any_element(),
                    p,
                ));
                groups.push(group.into_any_element());

                let mut ui_group = settings_group("界面字体与排版", p);
                let ui_current_family = ui_font_family(&settings, &self.available_ui_fonts);
                let ui_current_label = if ui_current_family.is_empty() {
                    "系统默认".to_owned()
                } else {
                    ui_current_family.clone()
                };
                let ui_open = self.font_dropdown == Some(FontDropdown::Ui);
                let ui_anchor = self.ui_font_anchor.clone();
                let ui_font_dropdown = div()
                    .id("ui-font-dropdown")
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .min_w(px(200.))
                    .h(px(32.))
                    .px(px(10.))
                    .rounded(px(5.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .text_size(ui_px(12.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.hover).border_color(p.border_strong))
                    .on_prepaint(move |bounds, _, _| ui_anchor.set(Some(bounds)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.font_dropdown = if this.font_dropdown == Some(FontDropdown::Ui) {
                                None
                            } else {
                                Some(FontDropdown::Ui)
                            };
                            cx.notify();
                        }),
                    )
                    .child(ui_current_label)
                    .child(
                        Icon::new(if ui_open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .with_size(px(12.)),
                    );
                ui_group = ui_group.child(settings_row(
                    "界面字体",
                    "标签、菜单与面板标题等界面文字；下拉选择本机已安装的字体",
                    ui_font_dropdown.into_any_element(),
                    p,
                ));
                let mut ui_size_row = h_flex().items_center().gap(px(6.));
                for size in [12, 13, 14, 15] {
                    let active = (settings.appearance.ui_font_size - size as f32).abs() < 0.5;
                    ui_size_row = ui_size_row.child(
                        div()
                            .id(SharedString::from(format!("ui-size-{size}")))
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(5.))
                            .text_size(ui_px(12.))
                            .cursor_pointer()
                            .bg(if active { p.surface } else { p.surface2 })
                            .text_color(if active { p.fg } else { p.fg_muted })
                            .when(active, |this| this.font_weight(FontWeight::SEMIBOLD))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.appearance.ui_font_size = size as f32;
                                apply_editor_font(&this.settings, cx);
                                this.persist_settings();
                                cx.notify();
                            }))
                            .child(format!("{size}px")),
                    );
                }
                ui_group = ui_group.child(settings_row(
                    "界面字号",
                    "默认 13px，范围 11–16px",
                    ui_size_row.into_any_element(),
                    p,
                ));
                groups.push(ui_group.into_any_element());

                let mut explorer = settings_group("资源管理器", p);
                let mut indent_stepper = h_flex().items_center().gap(px(8.));
                indent_stepper = indent_stepper
                    .child(settings_icon_button(
                        "explorer-indent-dec",
                        "−",
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.settings.appearance.explorer_indent =
                                (this.settings.appearance.explorer_indent - 2.0).clamp(8.0, 28.0);
                            this.persist_settings();
                            cx.notify();
                        }),
                    ))
                    .child(div().min_w(px(44.)).text_center().child(format!(
                        "{}px",
                        settings.appearance.explorer_indent.round() as i32
                    )))
                    .child(settings_icon_button(
                        "explorer-indent-inc",
                        "＋",
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.settings.appearance.explorer_indent =
                                (this.settings.appearance.explorer_indent + 2.0).clamp(8.0, 28.0);
                            this.persist_settings();
                            cx.notify();
                        }),
                    ));
                explorer = explorer.child(settings_row(
                    "层级缩进",
                    "子级相对父级的水平缩进，范围 8–28px",
                    indent_stepper.into_any_element(),
                    p,
                ));
                let mut row_stepper = h_flex().items_center().gap(px(8.));
                row_stepper = row_stepper
                    .child(settings_icon_button(
                        "explorer-row-dec",
                        "−",
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.settings.appearance.explorer_row_height =
                                (this.settings.appearance.explorer_row_height - 2.0)
                                    .clamp(20.0, 36.0);
                            this.persist_settings();
                            cx.notify();
                        }),
                    ))
                    .child(div().min_w(px(44.)).text_center().child(format!(
                        "{}px",
                        settings.appearance.explorer_row_height.round() as i32
                    )))
                    .child(settings_icon_button(
                        "explorer-row-inc",
                        "＋",
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.settings.appearance.explorer_row_height =
                                (this.settings.appearance.explorer_row_height + 2.0)
                                    .clamp(20.0, 36.0);
                            this.persist_settings();
                            cx.notify();
                        }),
                    ));
                explorer = explorer.child(settings_row(
                    "行高",
                    "文件树每行最小高度，范围 20–36px",
                    row_stepper.into_any_element(),
                    p,
                ));
                groups.push(explorer.into_any_element());
            }
            1 => {
                let mut group = settings_group("字体与排版", p);
                // 编辑器字体：下拉框（点击展开候选列表）
                let current_font = editor_font_family(
                    &settings,
                    &self.available_mono_fonts,
                    &default_mono_font(cx),
                );
                let editor_open = self.font_dropdown == Some(FontDropdown::Editor);
                let editor_anchor = self.editor_font_anchor.clone();
                let font_dropdown = div()
                    .id("editor-font-dropdown")
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .min_w(px(200.))
                    .h(px(32.))
                    .px(px(10.))
                    .rounded(px(5.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .text_size(ui_px(12.))
                    .cursor_pointer()
                    .font_family(current_font.clone())
                    .hover(move |style| style.bg(p.hover).border_color(p.border_strong))
                    .on_prepaint(move |bounds, _, _| editor_anchor.set(Some(bounds)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.font_dropdown = if this.font_dropdown == Some(FontDropdown::Editor)
                            {
                                None
                            } else {
                                Some(FontDropdown::Editor)
                            };
                            cx.notify();
                        }),
                    )
                    .child(current_font)
                    .child(
                        Icon::new(if editor_open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .with_size(px(12.)),
                    );
                group = group.child(settings_row(
                    "编辑器字体",
                    "下拉选择本机已安装的等宽字体",
                    font_dropdown.into_any_element(),
                    p,
                ));
                let mut font_stepper = h_flex().items_center().gap(px(8.));
                font_stepper = font_stepper
                    .child(settings_icon_button(
                        "font-dec",
                        "−",
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.settings.editor.font_size =
                                (this.settings.editor.font_size - 1.0).clamp(9.0, 28.0);
                            apply_editor_font(&this.settings, cx);
                            this.persist_settings();
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .min_w(px(44.))
                            .text_center()
                            .child(format!("{}", settings.editor.font_size as i32)),
                    )
                    .child(settings_icon_button(
                        "font-inc",
                        "＋",
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.settings.editor.font_size =
                                (this.settings.editor.font_size + 1.0).clamp(9.0, 28.0);
                            apply_editor_font(&this.settings, cx);
                            this.persist_settings();
                            cx.notify();
                        }),
                    ));
                group = group.child(settings_row(
                    "字号（px）",
                    "13px 为默认值，范围 9–28px",
                    font_stepper.into_any_element(),
                    p,
                ));
                let mut line_stepper = h_flex().items_center().gap(px(8.));
                line_stepper = line_stepper
                    .child(settings_icon_button(
                        "line-dec",
                        "−",
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.settings.editor.line_height =
                                (this.settings.editor.line_height - 0.05).clamp(1.2, 2.2);
                            apply_editor_font(&this.settings, cx);
                            this.persist_settings();
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .min_w(px(44.))
                            .text_center()
                            .font_family("Cascadia Mono")
                            .child(format!("{:.2}", settings.editor.line_height)),
                    )
                    .child(settings_icon_button(
                        "line-inc",
                        "＋",
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.settings.editor.line_height =
                                (this.settings.editor.line_height + 0.05).clamp(1.2, 2.2);
                            apply_editor_font(&this.settings, cx);
                            this.persist_settings();
                            cx.notify();
                        }),
                    ));
                group = group.child(settings_row(
                    "行高",
                    "相对字号的倍数，1.62 为默认值",
                    line_stepper.into_any_element(),
                    p,
                ));
                let mut tab_stepper = h_flex().items_center().gap(px(8.));
                tab_stepper = tab_stepper
                    .child(settings_icon_button(
                        "tab-dec",
                        "−",
                        p,
                        cx.listener(|this, _, window, cx| {
                            this.settings.editor.tab_size =
                                this.settings.editor.tab_size.saturating_sub(1).max(1);
                            this.apply_editor_settings_to_active(window, cx);
                            this.persist_settings();
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .min_w(px(44.))
                            .text_center()
                            .child(format!("{} 空格", settings.editor.tab_size)),
                    )
                    .child(settings_icon_button(
                        "tab-inc",
                        "＋",
                        p,
                        cx.listener(|this, _, window, cx| {
                            this.settings.editor.tab_size =
                                (this.settings.editor.tab_size + 1).min(8);
                            this.apply_editor_settings_to_active(window, cx);
                            this.persist_settings();
                            cx.notify();
                        }),
                    ));
                group = group.child(settings_row(
                    "缩进宽度",
                    "Tab 宽度与空格转换",
                    tab_stepper.into_any_element(),
                    p,
                ));
                groups.push(group.into_any_element());

                let mut behavior = settings_group("编辑行为", p);
                behavior = behavior
                    .child(settings_row(
                        "自动换行",
                        "长行在编辑区宽度内折行显示",
                        Switch::new("set-word-wrap")
                            .checked(settings.editor.word_wrap)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.editor.word_wrap = *checked;
                                this.persist_settings();
                                cx.notify();
                            }))
                            .into_any_element(),
                        p,
                    ))
                    .child(settings_row(
                        "括号自动闭合",
                        "输入左括号时自动补全右括号",
                        Switch::new("set-auto-close")
                            .checked(settings.editor.auto_close_brackets)
                            .on_change(cx.listener(|this, checked: &bool, window, cx| {
                                this.settings.editor.auto_close_brackets = *checked;
                                this.apply_editor_settings_to_active(window, cx);
                                this.persist_settings();
                                cx.notify();
                            }))
                            .into_any_element(),
                        p,
                    ))
                    .child(settings_row(
                        "智能缩进",
                        "回车时沿用上一行缩进",
                        Switch::new("set-smart-indent")
                            .checked(settings.editor.smart_indent)
                            .on_change(cx.listener(|this, checked: &bool, window, cx| {
                                this.settings.editor.smart_indent = *checked;
                                this.apply_editor_settings_to_active(window, cx);
                                this.persist_settings();
                                cx.notify();
                            }))
                            .into_any_element(),
                        p,
                    ));
                groups.push(behavior.into_any_element());
            }
            2 => {
                let mut group = settings_group("服务器路径（留空自动探测本机环境）", p);
                for (index, kind) in openstark_lsp::ServerKind::ALL.iter().enumerate() {
                    let (running, failure) = self
                        .settings_lsp_statuses
                        .iter()
                        .find(|(k, _, _)| k == kind)
                        .map(|(_, running, failure)| (*running, failure.clone()))
                        .unwrap_or((false, String::new()));
                    let status_color = if running { p.success } else { p.fg_muted };
                    let status_text = if running {
                        "运行中"
                    } else if failure.is_empty() {
                        "未启动"
                    } else {
                        "未检测到"
                    };
                    let mut control = div().flex().flex_col().gap(px(4.)).flex_1().min_w(px(0.));
                    control = control
                        .child(Input::new(&self.settings_lsp_inputs[index]))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(ui_px(11.))
                                .text_color(status_color)
                                .child(
                                    div()
                                        .size(px(7.))
                                        .rounded_full()
                                        .bg(status_color)
                                        .flex_none(),
                                )
                                .child(status_text),
                        );
                    let label = match kind {
                        openstark_lsp::ServerKind::Jdtls => "Java（jdtls）",
                        openstark_lsp::ServerKind::TypeScript => "TypeScript / JavaScript",
                        openstark_lsp::ServerKind::Html => "HTML",
                        openstark_lsp::ServerKind::Css => "CSS",
                        openstark_lsp::ServerKind::Json => "JSON",
                    };
                    let desc = format!("可执行文件：{}", kind.executable());
                    group = group.child(settings_row(label, &desc, control.into_any_element(), p));
                }
                groups.push(group.into_any_element());
            }
            3 => {
                let mut group = settings_group("Shell", p);
                group = group.child(settings_row(
                    "可执行文件",
                    "留空使用 Windows 默认 powershell.exe",
                    Input::new(&self.settings_shell_input).into_any_element(),
                    p,
                ));
                groups.push(group.into_any_element());
            }
            4 => {
                let mut group = settings_group("存储与备份", p);
                let knowledge_root = self.knowledge.root.display().to_string();
                let last_backup = if settings.knowledge.last_backup.is_empty() {
                    "尚未备份".to_owned()
                } else {
                    settings.knowledge.last_backup.clone()
                };
                group = group
                    .child(settings_row(
                        "知识库目录",
                        "data/knowledge，卸载时安装器会提示备份",
                        div()
                            .text_size(ui_px(12.))
                            .text_color(p.fg2)
                            .child(knowledge_root)
                            .into_any_element(),
                        p,
                    ))
                    .child(settings_row(
                        "上次备份",
                        "备份到用户选择的位置",
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(ui_px(12.))
                                    .text_color(p.fg2)
                                    .child(last_backup),
                            )
                            .child(settings_action_button(
                                "backup-knowledge",
                                "备份知识库…",
                                p,
                                cx.listener(|this, _, _, cx| {
                                    this.backup_knowledge_dialog(cx);
                                }),
                            ))
                            .into_any_element(),
                        p,
                    ));
                groups.push(group.into_any_element());
            }
            6 => {
                // 之前下载好的安装包已在 cache/updates 中时，恢复「已下载」状态与打开入口
                if self.upgrade_download.is_none()
                    && let Some(data_dir) = self.data_dir.clone()
                    && let Some(check) = self.upgrade_check.clone()
                    && check.available
                    && !check.download_url.is_empty()
                    && let Some(file_name) = check.download_url.rsplit('/').next()
                {
                    let path = data_dir.join("cache").join("updates").join(file_name);
                    if let Ok(meta) = std::fs::metadata(&path)
                        && meta.is_file()
                    {
                        let size = meta.len();
                        self.upgrade_download = Some(UpgradeDownloadState {
                            dest: path.clone(),
                            received: size,
                            total: size,
                            running: false,
                            outcome: Some(Ok(path)),
                        });
                    }
                }
                let mut upgrade_group = settings_group("版本更新", p);
                let current = crate::upgrade::current_version();
                let mut version_control = h_flex().items_center().gap(px(8.)).flex_wrap();
                version_control = version_control.child(settings_action_button(
                    "check-upgrade",
                    "检查更新",
                    p,
                    cx.listener(|this, _, _, cx| this.check_upgrade_async(cx)),
                ));
                upgrade_group = upgrade_group.child(settings_row(
                    "当前版本",
                    "更新检查与安装包下载优先使用 Gitee 镜像，GitHub 备用",
                    h_flex()
                        .items_center()
                        .gap(px(10.))
                        .child(format!("OpenStark {current}"))
                        .child(version_control)
                        .into_any_element(),
                    p,
                ));
                if let Some(state) = self.upgrade_download.clone() {
                    let (label, desc, control): (&str, String, gpui::AnyElement) = if state.running
                    {
                        let pct = upgrade::progress_percent(state.received, state.total);
                        let detail = match pct {
                            Some(pct) => format!(
                                "{} / {} · {}%",
                                human_size(state.received),
                                human_size(state.total),
                                pct
                            ),
                            None => format!("已下载 {}", human_size(state.received)),
                        };
                        let ratio = pct.map(|pct| pct as f32 / 100.).unwrap_or(0.);
                        (
                            "正在下载安装包",
                            "从 Gitee 镜像下载到 data/cache/updates（失败自动切换 GitHub）"
                                .to_owned(),
                            h_flex()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .w(px(180.))
                                        .h(px(6.))
                                        .rounded(px(3.))
                                        .bg(p.surface2)
                                        .child(
                                            div()
                                                .h(px(6.))
                                                .rounded(px(3.))
                                                .bg(p.accent)
                                                .w(px(180. * ratio)),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(ui_px(12.))
                                        .text_color(p.fg_muted)
                                        .child(detail),
                                )
                                .into_any_element(),
                        )
                    } else {
                        match state.outcome {
                            Some(Ok(path)) => {
                                let open_path = path.clone();
                                let reveal_path = path.clone();
                                (
                                    "安装包已下载",
                                    format!("已保存到 {}", path.display()),
                                    h_flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .flex_wrap()
                                        .child(settings_action_button(
                                            "run-installer",
                                            "打开安装包",
                                            p,
                                            move |_, _, cx| cx.open_with_system(&open_path),
                                        ))
                                        .child(settings_action_button(
                                            "reveal-installer",
                                            "打开所在文件夹",
                                            p,
                                            move |_, _, cx| cx.reveal_path(&reveal_path),
                                        ))
                                        .into_any_element(),
                                )
                            }
                            Some(Err(err)) => {
                                let mut control = h_flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .flex_wrap()
                                    .text_color(p.danger);
                                if state.dest.is_file() {
                                    let open_path = state.dest.clone();
                                    let reveal_path = state.dest.clone();
                                    control = control
                                        .child(format!("{}（已保留上次下载）", err))
                                        .child(settings_action_button(
                                            "run-installer",
                                            "打开安装包",
                                            p,
                                            move |_, _, cx| cx.open_with_system(&open_path),
                                        ))
                                        .child(settings_action_button(
                                            "reveal-installer",
                                            "打开所在文件夹",
                                            p,
                                            move |_, _, cx| cx.reveal_path(&reveal_path),
                                        ));
                                } else {
                                    control = control.child(err);
                                }
                                (
                                    "下载安装包失败",
                                    "已保留上次下载，可重新下载".to_owned(),
                                    control.into_any_element(),
                                )
                            }
                            None => ("下载安装包", String::new(), div().into_any_element()),
                        }
                    };
                    upgrade_group = upgrade_group.child(settings_row(label, &desc, control, p));
                }
                if let Some(check) = self.upgrade_check.clone() {
                    if check.available {
                        let mut actions = h_flex().gap(px(6.)).flex_wrap();
                        if !check.url.is_empty() {
                            let url = check.url.clone();
                            actions = actions.child(settings_action_button(
                                "open-release",
                                "打开发布页",
                                p,
                                move |_, _, cx| cx.open_url(&url),
                            ));
                        }
                        let downloading = self
                            .upgrade_download
                            .as_ref()
                            .is_some_and(|state| state.running);
                        if !check.download_url.is_empty() && !downloading {
                            let url = check.download_url.clone();
                            let label = if self
                                .upgrade_download
                                .as_ref()
                                .is_some_and(|state| state.outcome.is_some())
                            {
                                "重新下载"
                            } else {
                                "下载安装包"
                            };
                            actions = actions.child(settings_action_button(
                                "download-release",
                                label,
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    this.download_upgrade(url.clone(), cx);
                                }),
                            ));
                        }
                        let published = check
                            .published_at
                            .split('T')
                            .next()
                            .unwrap_or("")
                            .to_owned();
                        upgrade_group = upgrade_group.child(settings_row(
                            format!("发现新版本 {}", check.latest).as_str(),
                            &if published.is_empty() {
                                "Gitee 镜像 / GitHub Release".to_owned()
                            } else {
                                format!("Gitee 镜像 / GitHub Release · {published}")
                            },
                            actions.into_any_element(),
                            p,
                        ));
                        if !check.notes.trim().is_empty() {
                            let mut notes = div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .p(px(10.))
                                .rounded(px(7.))
                                .bg(p.surface2)
                                .text_size(ui_px(12.))
                                .text_color(p.fg2);
                            for block in parse_markdown_blocks(&check.notes) {
                                notes = notes.child(match block {
                                    MarkdownBlock::Heading(text) => div()
                                        .mt(px(6.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.fg)
                                        .child(text)
                                        .into_any_element(),
                                    MarkdownBlock::Item(text) => div()
                                        .pl(px(10.))
                                        .child(format!("• {text}"))
                                        .into_any_element(),
                                    MarkdownBlock::Paragraph(text) => {
                                        div().child(text).into_any_element()
                                    }
                                    MarkdownBlock::Blank => div().h(px(4.)).into_any_element(),
                                });
                            }
                            upgrade_group = upgrade_group.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .px(px(12.))
                                    .py(px(10.))
                                    .child(
                                        div()
                                            .text_size(ui_px(12.))
                                            .text_color(p.fg_muted)
                                            .child("更新说明"),
                                    )
                                    .child(notes),
                            );
                        }
                    } else {
                        upgrade_group = upgrade_group.child(settings_row(
                            "状态",
                            &format!("已是最新版本（{current}）"),
                            div().into_any_element(),
                            p,
                        ));
                    }
                }
                groups.push(upgrade_group.into_any_element());
            }
            7 => {
                let mut recent_card = settings_group("最近工作区", p);
                if settings_recent_is_empty(&self.session) {
                    recent_card = recent_card.child(
                        div()
                            .px(px(12.))
                            .py(px(12.))
                            .text_size(ui_px(12.))
                            .text_color(p.fg_muted)
                            .child("暂无最近工作区"),
                    );
                } else {
                    for (index, project) in
                        self.session.recent_projects.clone().into_iter().enumerate()
                    {
                        let target = PathBuf::from(&project);
                        let name = target
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| project.clone());
                        recent_card = recent_card.child(
                            div()
                                .id(("settings-recent-project", index))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.))
                                .px(px(12.))
                                .py(px(8.))
                                .cursor_pointer()
                                .hover(move |style| style.bg(p.hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.request_open_folder(target.clone(), cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .min_w(px(0.))
                                        .child(div().child(name))
                                        .child(
                                            div()
                                                .text_size(ui_px(11.))
                                                .text_color(p.fg_muted)
                                                .child(project.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .px(px(10.))
                                        .py(px(4.))
                                        .rounded(px(5.))
                                        .bg(p.surface2)
                                        .text_size(ui_px(12.))
                                        .child("打开"),
                                ),
                        );
                    }
                }
                groups.push(recent_card.into_any_element());
            }
            8 => {
                let current = crate::upgrade::current_version();
                let mut about = settings_group("关于 OpenStark", p);
                about = about.child(
                    h_flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(12.))
                        .py(px(12.))
                        .child(gpui::img(app_icon_image(self.dark)).size(px(40.)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(ui_px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(format!("OpenStark {current}")),
                                )
                                .child(
                                    div()
                                        .text_size(ui_px(12.))
                                        .text_color(p.fg_muted)
                                        .child("个人自用的 Windows 轻量代码编辑器"),
                                ),
                        ),
                );
                about = about.child(settings_row(
                    "检查更新",
                    "跳转到「更新」页并检查新版本",
                    h_flex()
                        .items_center()
                        .child(settings_action_button(
                            "about-check-upgrade",
                            "检查更新",
                            p,
                            cx.listener(|this, _, _, cx| {
                                this.settings_category = SETTINGS_UPDATES;
                                this.check_upgrade_async(cx);
                                cx.notify();
                            }),
                        ))
                        .into_any_element(),
                    p,
                ));
                let link = |id: &'static str, label: &'static str, url: &'static str| {
                    let mut row = h_flex().items_center().gap(px(8.)).min_w(px(0.));
                    row = row.child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(ui_px(12.))
                            .text_color(p.fg_muted)
                            .child(url),
                    );
                    row = row.child(settings_action_button(id, label, p, move |_, _, cx| {
                        cx.open_url(url)
                    }));
                    row.into_any_element()
                };
                about = about.child(settings_row(
                    "官网",
                    "功能介绍、界面截图与安装包下载",
                    link(
                        "about-link-site",
                        "打开官网",
                        "https://liuzz-plus.github.io/OpenStark/",
                    ),
                    p,
                ));
                about = about.child(settings_row(
                    "GitHub",
                    "源码仓库与 Release",
                    link(
                        "about-link-github",
                        "打开仓库",
                        "https://github.com/liuzz-plus/OpenStark",
                    ),
                    p,
                ));
                about = about.child(settings_row(
                    "Gitee 镜像",
                    "国内分发镜像",
                    link(
                        "about-link-gitee",
                        "打开镜像",
                        "https://gitee.com/PlusLZZ/OpenStark",
                    ),
                    p,
                ));
                groups.push(about.into_any_element());
            }
            5 => {
                let mut group = settings_group("全局快捷键（点击修改，格式如 ctrl-shift-p）", p);
                for action in crate::settings::ShortcutAction::ALL {
                    let value = settings.shortcuts.get(action).to_owned();
                    group = group.child(
                        div()
                            .id(SharedString::from(format!("shortcut-{}", action.label())))
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(12.))
                            .py(px(8.))
                            .cursor_pointer()
                            .hover(move |style| style.bg(p.hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let current = this.settings.shortcuts.get(action).to_owned();
                                this.prompt_state = Some(InputPrompt {
                                    title: "修改快捷键".into(),
                                    action: PromptAction::Shortcut(action),
                                });
                                let placeholder: SharedString = "按键串，如 ctrl-shift-p".into();
                                this.prompt_input.update(cx, |state, cx| {
                                    state.set_placeholder(placeholder, window, cx);
                                    state.set_value(current, window, cx);
                                    state.focus(window, cx);
                                });
                                cx.notify();
                            }))
                            .child(div().child(action.label()))
                            .child(
                                div()
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .bg(p.surface2)
                                    .border_1()
                                    .border_color(p.border)
                                    .text_size(ui_px(12.))
                                    .child(value),
                            ),
                    );
                }
                groups.push(group.into_any_element());
            }
            _ => {}
        }

        let mut panel = div().flex().flex_col().gap(px(16.)).max_w(px(760.));
        for (index, group) in groups.into_iter().enumerate() {
            // 有二级分类且已选中子项时只显示对应分组；未选时显示该分类全部设置
            if subs.is_empty() || selected_sub.is_none_or(|sub| index == sub) {
                panel = panel.child(group);
            }
        }
        body = body.child(panel);

        // 左右两栏都撑满高度：左栏导航与右栏内容各自独立滚动
        h_flex()
            .size_full()
            .items_stretch()
            .bg(p.side_bg)
            .text_color(p.fg)
            .child(nav)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .bg(p.bg)
                    .child(body),
            )
    }

    pub(super) fn render_welcome(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut page = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .p(px(32.))
            .bg(p.bg)
            .text_color(p.fg)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(60.))
                    .rounded(px(7.))
                    .child(gpui::img(app_icon_image(self.dark)).size(px(60.))),
            )
            .child(
                div()
                    .text_size(ui_px(24.))
                    .font_weight(FontWeight::BOLD)
                    .child("OpenStark"),
            )
            .child(
                div()
                    .text_size(ui_px(14.))
                    .text_color(p.fg_muted)
                    .child("打开文件夹开始编辑，或按 Ctrl+P 快速打开文件"),
            )
            .child(
                h_flex()
                    .mt(px(6.))
                    .gap(px(10.))
                    .child(
                        div()
                            .id("welcome-open-folder")
                            .h(px(30.))
                            .flex()
                            .items_center()
                            .px(px(12.))
                            .rounded(px(5.))
                            .bg(p.accent)
                            .text_color(gpui::white())
                            .text_size(ui_px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .hover(move |style| style.bg(p.accent.opacity(0.88)))
                            .on_click(cx.listener(|this, _, _, cx| this.prompt_open_folder(cx)))
                            .child("打开文件夹"),
                    )
                    .child(
                        div()
                            .id("welcome-quick-open")
                            .h(px(30.))
                            .flex()
                            .items_center()
                            .px(px(12.))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .text_size(ui_px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .hover(move |style| style.bg(p.hover))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_overlay(OverlayMode::QuickOpen, window, cx)
                            }))
                            .child("快速打开"),
                    ),
            );
        let recent: Vec<String> = self
            .session
            .recent_projects
            .iter()
            .filter(|path| Path::new(path).is_dir())
            .take(8)
            .cloned()
            .collect();
        if !recent.is_empty() {
            let mut list = div()
                .id("welcome-recent")
                .mt(px(22.))
                .w(px(480.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .px(px(4.))
                        .text_size(ui_px(11.))
                        .text_color(p.fg_muted)
                        .child("最近工作区"),
                );
            for (index, path) in recent.into_iter().enumerate() {
                let target = PathBuf::from(&path);
                let name = target
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone());
                list = list.child(
                    div()
                        .id(("welcome-recent-item", index))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(9.))
                        .rounded(px(5.))
                        .text_size(ui_px(12.))
                        .text_color(p.fg2)
                        .cursor_pointer()
                        .hover(move |style| style.bg(p.hover).text_color(p.fg))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.request_open_folder(target.clone(), cx);
                        }))
                        .child(Icon::new(IconName::Folder).with_size(px(14.)))
                        .child(div().flex_1().child(name))
                        .child(
                            div()
                                .text_size(ui_px(10.))
                                .text_color(p.fg_muted)
                                .child(path.clone()),
                        ),
                );
            }
            page = page.child(list);
        }
        page
    }
}

pub(super) fn settings_group(title: &str, p: Palette) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(7.))
        .bg(p.surface)
        .border_1()
        .border_color(p.border.opacity(0.55))
        .shadow_sm()
        .overflow_hidden()
        .child(
            div()
                .px(px(16.))
                .py(px(12.))
                .border_b_1()
                .border_color(p.border.opacity(0.6))
                .text_size(ui_px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(p.fg_muted)
                .child(title.to_owned()),
        )
}

pub(super) fn settings_row(
    label: &str,
    desc: &str,
    control: gpui::AnyElement,
    p: Palette,
) -> gpui::Div {
    h_flex()
        .items_center()
        .gap(px(16.))
        .px(px(16.))
        .py(px(12.))
        .border_b_1()
        .border_color(p.border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .w(px(210.))
                .flex_shrink_0()
                .child(
                    div()
                        .text_size(ui_px(13.))
                        .text_color(p.fg)
                        .font_weight(FontWeight::MEDIUM)
                        .child(label.to_owned()),
                )
                .when(!desc.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(ui_px(11.))
                            .text_color(p.fg_muted)
                            .child(desc.to_owned()),
                    )
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .items_center()
                .child(control),
        )
}

pub(super) fn settings_icon_button(
    id: &'static str,
    label: &'static str,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded(px(5.))
        .bg(p.surface2)
        .border_1()
        .border_color(p.border)
        .text_color(p.fg2)
        .text_size(ui_px(12.))
        .cursor_pointer()
        .hover(move |style| style.bg(p.hover).text_color(p.fg))
        .on_click(on_click)
        .child(label)
}

pub(super) fn settings_action_button(
    id: &'static str,
    label: &'static str,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(10.))
        .py(px(5.))
        .rounded(px(5.))
        .bg(p.surface2)
        .border_1()
        .border_color(p.border)
        .text_size(ui_px(12.))
        .cursor_pointer()
        .hover(move |style| style.bg(p.hover).text_color(p.fg))
        .on_click(on_click)
        .child(label)
}

impl AppShell {
    /// 保存当前会话（工作区、打开文件、激活文件、最近工作区）到 `data/state/session.toml`。
    pub fn persist_session(&mut self) {
        let Some(data_dir) = &self.data_dir else {
            return;
        };
        let mut state = self.session.clone();
        let files: Vec<String> = self
            .tabs
            .iter()
            .filter_map(|tab| {
                if matches!(tab.content, TabContent::Editor { .. }) && tab.remote.is_none() {
                    tab.path
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned())
                } else {
                    None
                }
            })
            .collect();
        let active = self
            .tabs
            .get(self.active_tab)
            .filter(|tab| tab.remote.is_none())
            .and_then(|tab| tab.path.as_ref())
            .map(|path| path.to_string_lossy().into_owned());
        state.update_from_tabs(self.workspace.root(), &files, active.as_deref());
        let _ = state.save(data_dir);
    }

    /// 启动时恢复上次会话：工作区、打开的文件（已不存在的跳过）。
    pub(super) fn restore_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self
            .session
            .last_workspace
            .clone()
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
        else {
            return;
        };
        let open_files = self.session.open_files.clone();
        let active_file = self.session.active_file.clone();
        self.open_folder(workspace, cx);
        for file in open_files {
            let path = PathBuf::from(&file);
            if path.is_file() {
                self.open_file(path, window, cx);
            }
        }
        if let Some(active) = active_file {
            let path = PathBuf::from(&active);
            if let Some(index) = self
                .tabs
                .iter()
                .position(|tab| tab.path.as_deref() == Some(path.as_path()))
            {
                self.active_tab = index;
                self.sync_preview_visibility(cx);
                self.focus_editor(window, cx);
            }
        }
    }

    /// 记录最近工作区（打开文件夹时调用）。
    pub(super) fn remember_recent(&mut self, root: &Path) {
        self.session.touch_recent(root);
        if let Some(data_dir) = &self.data_dir {
            let _ = self.session.save(data_dir);
        }
    }

    /// 启动时在后台静默检查升级（每 24 小时至多一次），不阻塞 UI。
    pub(super) fn spawn_upgrade_prefetch(&mut self, cx: &mut Context<Self>) {
        let Some(data_dir) = self.data_dir.clone() else {
            return;
        };
        let cached = UpgradeState::load(&data_dir);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0);
        if cached.is_fresh(now, 24 * 3600) {
            if !cached.latest_version.is_empty() {
                self.upgrade_check = Some(upgrade::evaluate_release(
                    upgrade::current_version(),
                    &upgrade::ReleaseInfo {
                        tag: cached.latest_version.clone(),
                        url: cached.url.clone(),
                        notes: cached.notes.clone(),
                        asset_url: cached.download_url.clone(),
                        published_at: cached.published_at.clone(),
                    },
                ));
            }
            return;
        }
        let api_urls = upgrade_api_urls();
        let data_dir_bg = data_dir.clone();
        let task = cx.background_executor().spawn(async move {
            let fetcher = |url: &str| upgrade::fetch_release_body(url);
            upgrade::check_with_fallback(&data_dir_bg, &api_urls, &fetcher)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                if let Ok(check) = result {
                    if check.available {
                        // 后台发现新版本：写入通知历史
                        shell.show_background_notification(format!(
                            "发现新版本 {}（当前 {}）",
                            check.latest,
                            upgrade::current_version()
                        ));
                    }
                    shell.upgrade_check = Some(check);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 手动检查更新（在后台执行，完成后提示）。
    pub(super) fn check_upgrade_async(&mut self, cx: &mut Context<Self>) {
        if self.upgrade_checking {
            return;
        }
        let Some(data_dir) = self.data_dir.clone() else {
            return;
        };
        self.upgrade_checking = true;
        let api_urls = upgrade_api_urls();
        let data_dir_bg = data_dir.clone();
        let task = cx.background_executor().spawn(async move {
            let fetcher = |url: &str| upgrade::fetch_release_body(url);
            upgrade::check_with_fallback(&data_dir_bg, &api_urls, &fetcher)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell, cx| {
                shell.upgrade_checking = false;
                match result {
                    Ok(check) => {
                        shell.upgrade_check = Some(check);
                    }
                    Err(err) => shell.show_toast(format!("检查更新失败：{err}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

/// 最近工作区列表是否为空。
fn settings_recent_is_empty(session: &SessionState) -> bool {
    session.recent_projects.is_empty()
}

/// 升级检查 API 地址列表：Gitee 镜像优先（国内易访问），GitHub 备用；可用环境变量覆盖为单一地址。
fn upgrade_api_urls() -> Vec<String> {
    if let Ok(url) = std::env::var("OPENSTARK_UPGRADE_API") {
        return vec![url];
    }
    vec![
        "https://gitee.com/api/v5/repos/PlusLZZ/OpenStark/releases/latest".to_owned(),
        "https://api.github.com/repos/liuzz-plus/OpenStark/releases/latest".to_owned(),
    ]
}

/// 应用内安装包下载状态。
#[derive(Clone)]
pub(super) struct UpgradeDownloadState {
    /// 目标安装包路径。
    dest: PathBuf,
    /// 已下载字节。
    received: u64,
    /// 总字节（Content-Length；未知时为 0）。
    total: u64,
    /// 是否仍在下载。
    running: bool,
    /// 结束后的结果：成功为目标路径，失败为错误信息。
    outcome: Option<Result<PathBuf, String>>,
}

impl AppShell {
    pub(super) fn set_theme_preference(
        &mut self,
        preference: ThemePreference,
        cx: &mut Context<Self>,
    ) {
        self.settings.appearance.theme = preference;
        let system_dark = matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        self.dark = preference.is_dark(system_dark);
        let mode = if self.dark {
            gpui_component::ThemeMode::Dark
        } else {
            gpui_component::ThemeMode::Light
        };
        gpui_component::Theme::change(mode, None, cx);
        apply_editor_theme(self.dark, cx);
        apply_editor_font(&self.settings, cx);
        self.persist_settings();
        for tab in &self.tabs {
            if let TabContent::Preview { view, .. } = &tab.content {
                view.update(cx, |view, _| view.set_dark(self.dark));
            }
            if let Some(view) = &tab.md_preview {
                view.update(cx, |view, _| view.set_dark(self.dark));
            }
        }
        cx.notify();
    }

    pub(super) fn persist_settings(&self) {
        if let Some(data_dir) = &self.data_dir {
            let _ = self.settings.save(data_dir);
        }
    }
}

impl AppShell {
    /// 设置页输入框订阅：语言服务器路径、终端 Shell 与编辑器字体修改后立即持久化。
    pub(super) fn subscribe_settings_inputs(&mut self, cx: &mut Context<Self>) {
        for (index, kind) in openstark_lsp::ServerKind::ALL.iter().enumerate() {
            let input = self.settings_lsp_inputs[index].clone();
            let kind = *kind;
            let sub = cx.subscribe(&input, move |this: &mut Self, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let value = this.settings_lsp_inputs[index]
                        .read(cx)
                        .value()
                        .trim()
                        .to_owned();
                    *this.settings.lsp.get_mut(kind) = value;
                    this.persist_settings();
                }
            });
            self.subscriptions.push(sub);
        }
        let shell_input = self.settings_shell_input.clone();
        let shell_sub = cx.subscribe(
            &shell_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    this.settings.terminal.shell =
                        this.settings_shell_input.read(cx).value().trim().to_owned();
                    this.persist_settings();
                }
            },
        );
        self.subscriptions.push(shell_sub);
        let font_input = self.settings_font_input.clone();
        let font_sub = cx.subscribe(&font_input, |this: &mut Self, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                this.settings.editor.font_family =
                    this.settings_font_input.read(cx).value().trim().to_owned();
                apply_editor_font(&this.settings, cx);
                this.persist_settings();
            }
        });
        self.subscriptions.push(font_sub);
    }
}

impl AppShell {
    /// 字体下拉候选（编辑器字体 / 界面字体）：按触发器 bounds 定位在下方，避让窗口边缘。
    pub(super) fn render_font_dropdown(
        &self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let kind = self.font_dropdown?;
        if !self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| matches!(tab.content, TabContent::Settings))
        {
            return None;
        }
        let anchor = match kind {
            FontDropdown::Editor => self.editor_font_anchor.get(),
            FontDropdown::Ui => self.ui_font_anchor.get(),
        }?;
        let (options, current, is_editor) = match kind {
            FontDropdown::Editor => {
                let default_family = default_mono_font(cx);
                let current =
                    editor_font_family(&self.settings, &self.available_mono_fonts, &default_family);
                let mut options = self.available_mono_fonts.clone();
                if options.is_empty() {
                    options.push(current.clone());
                }
                (options, current, true)
            }
            FontDropdown::Ui => {
                let current = ui_font_family(&self.settings, &self.available_ui_fonts);
                let mut options = self.available_ui_fonts.clone();
                if options.is_empty() {
                    options.push(current.clone());
                }
                (options, current, false)
            }
        };
        let width = f32::from(anchor.size.width).max(200.);
        let window_width = f32::from(window.viewport_size().width);
        let left = f32::from(anchor.left()).min((window_width - width - 8.).max(8.));
        let top = f32::from(anchor.bottom()) + 4.;
        let mut list = div()
            .id("font-menu")
            .absolute()
            .top(px(top))
            .left(px(left))
            .w(px(width))
            .max_h(px(320.))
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
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for family in options.iter().cloned() {
            let active = current == family;
            let label = if family.is_empty() {
                "系统默认".to_owned()
            } else {
                family.clone()
            };
            let family_for_click = family.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!(
                        "font-option-{}",
                        if family.is_empty() { "system" } else { &family }
                    )))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(3.))
                    .text_size(ui_px(13.))
                    .font_family(if family.is_empty() {
                        ".SystemUIFont".into()
                    } else {
                        family.clone()
                    })
                    .cursor_pointer()
                    .text_color(if active { p.fg } else { p.fg2 })
                    .when(active, |this| this.bg(p.tint).text_color(p.accent_text))
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if is_editor {
                            this.settings.editor.font_family = family_for_click.clone();
                        } else {
                            this.settings.appearance.ui_font_family = family_for_click.clone();
                        }
                        this.font_dropdown = None;
                        apply_editor_font(&this.settings, cx);
                        this.persist_settings();
                        cx.notify();
                    }))
                    .child(label),
            );
        }
        Some(list.into_any_element())
    }
}
