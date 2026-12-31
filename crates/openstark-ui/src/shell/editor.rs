use super::*;

/// 把编辑器字号应用到 gpui-component 主题。
pub(crate) fn apply_editor_font(settings: &Settings, cx: &mut App) {
    let size = px(settings.editor.font_size.clamp(9.0, 28.0));
    let family = editor_font_family_from_app(settings, cx);
    let ui_size = px(settings.appearance.ui_font_size.clamp(11.0, 16.0));
    let ui_family: SharedString = if ui_font_family_from_app(settings, cx).is_empty() {
        ".SystemUIFont".into()
    } else {
        ui_font_family_from_app(settings, cx).into()
    };
    UI_FONT_SIZE_CENTI.store(
        (settings.appearance.ui_font_size.clamp(11.0, 16.0) * 100.) as u32,
        std::sync::atomic::Ordering::Relaxed,
    );
    gpui_component::Theme::update(cx, |theme| {
        theme.mono_font_size = size;
        theme.mono_font_family = family.into();
        // 程序界面字体：正文/小号/大号 token 同步字号与家族
        theme.font_family = ui_family;
        theme.font_size = ui_size;
    });
}

/// 界面字体：设置值优先；为空或本机未安装时用系统默认界面字体（`.SystemUIFont`）。
pub(crate) fn ui_font_family(settings: &Settings, available: &[String]) -> String {
    let configured = settings.appearance.ui_font_family.trim();
    if !configured.is_empty()
        && available
            .iter()
            .any(|name| name.eq_ignore_ascii_case(configured))
    {
        return configured.to_owned();
    }
    String::new()
}

/// App 版界面字体解析：首次调用枚举本机字体并缓存。
pub(crate) fn ui_font_family_from_app(settings: &Settings, cx: &App) -> String {
    static CACHE: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let available = CACHE.get_or_init(|| detect_ui_fonts(cx));
    ui_font_family(settings, available)
}

/// 界面字体：SystemUIFont 或设置值，并带 CJK 回退链。
pub(crate) fn ui_font(family: &str) -> gpui::Font {
    let family = if family.trim().is_empty() {
        ".SystemUIFont"
    } else {
        family.trim()
    };
    gpui::Font {
        family: family.into(),
        fallbacks: Some(gpui::FontFallbacks::from_fonts(vec![
            "Microsoft YaHei UI".to_owned(),
            "Microsoft YaHei".to_owned(),
            "Segoe UI".to_owned(),
        ])),
        ..Default::default()
    }
}

/// 编辑器字体：带上 CJK 回退链（代码字体缺中文字形时落到雅黑，避免系统 fallback 不一致）。
pub(crate) fn editor_font(family: impl Into<SharedString>) -> gpui::Font {
    gpui::Font {
        family: family.into(),
        fallbacks: Some(gpui::FontFallbacks::from_fonts(vec![
            "Microsoft YaHei UI".to_owned(),
            "Microsoft YaHei".to_owned(),
        ])),
        ..Default::default()
    }
}

/// 构造编辑器元素：应用字体家族（含 CJK 回退）、字号与行高（按文件类型覆盖优先）。
pub(crate) fn editor_element(
    state: &Entity<EditorState>,
    settings: &Settings,
    path: Option<&Path>,
    available: &[String],
    default_family: &str,
) -> impl IntoElement {
    let over = type_font_override(settings, path);
    let family = match over {
        Some(item) if !item.font_family.is_empty() => item.font_family.clone(),
        _ => editor_font_family(settings, available, default_family),
    };
    let font_size = over
        .map(|item| item.size_for(settings.editor.font_size))
        .unwrap_or(settings.editor.font_size)
        .clamp(9.0, 28.0);
    let line_height = over
        .map(|item| item.line_height_for(settings.editor.line_height))
        .unwrap_or(settings.editor.line_height)
        .clamp(1.2, 2.2);
    Editor::new(state)
        .size_full()
        .font(editor_font(family))
        .text_size(px(font_size))
        .line_height(relative(line_height))
}

/// App 版编辑器字体解析：首次调用枚举本机字体并缓存。
pub(crate) fn editor_font_family_from_app(settings: &Settings, cx: &App) -> String {
    static CACHE: std::sync::OnceLock<(Vec<String>, String)> = std::sync::OnceLock::new();
    let (available, default_family) = CACHE.get_or_init(|| {
        let available = detect_mono_fonts(cx);
        let default_family = default_mono_font(cx);
        (available, default_family)
    });
    editor_font_family(settings, available, default_family)
}

/// 编辑器等宽字体家族：设置值优先；为空或本机未安装时回退到可用默认字体。
/// `available` 为本机已安装字体列表，`default_family` 为回退默认值。
pub(crate) fn editor_font_family(
    settings: &Settings,
    available: &[String],
    default_family: &str,
) -> String {
    let configured = settings.editor.font_family.trim();
    if !configured.is_empty()
        && available
            .iter()
            .any(|name| name.eq_ignore_ascii_case(configured))
    {
        return configured.to_owned();
    }
    default_family.to_owned()
}

/// 按所在文件路径查找类型字体覆盖（扩展名匹配，返回第一个命中项）。
pub(crate) fn type_font_override<'a>(
    settings: &'a Settings,
    path: Option<&Path>,
) -> Option<&'a TypeFontOverride> {
    let extension = path?.extension()?.to_string_lossy().to_ascii_lowercase();
    settings
        .editor
        .type_overrides
        .iter()
        .find(|item| item.extension.eq_ignore_ascii_case(&extension))
}

/// 把主题设置应用到 gpui-component 的编辑器配色。
pub(crate) fn apply_editor_theme(dark: bool, cx: &mut App) {
    let p = Palette::for_dark(dark);
    gpui_component::Theme::update(cx, |theme| {
        theme.background = p.bg;
        theme.foreground = p.fg;
        theme.muted_foreground = p.fg_muted;
        theme.border = p.border;
        theme.selection = p.selection;
        theme.caret = p.accent;
        theme.accent = p.accent;
        theme.accent_foreground = p.fg;
        theme.primary = p.accent;
        theme.primary_foreground = gpui::white();
        theme.secondary = p.surface2;
        theme.secondary_foreground = p.fg;
        theme.secondary_hover = p.surface3;
        theme.secondary_active = p.surface3;
        theme.input = p.surface2;
        theme.title_bar = p.side_bg;
        theme.title_bar_border = p.border;
        theme.radius = px(8.);
        theme.radius_lg = px(12.);
    });
}

impl AppShell {
    pub(crate) fn new_terminal_session(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TerminalView> {
        let configured_shell = self.effective_terminal_shell();
        let view = cx.new(|cx| {
            let view = if configured_shell.is_empty() {
                TerminalView::new(110, 30)
            } else {
                TerminalView::new_with_shell(110, 30, &configured_shell)
            };
            view.spawn_refresh(cx);
            view
        });
        view.update(cx, |view, cx| view.focus(window, cx));
        view
    }

    /// 打开终端标签页；已存在终端标签时追加会话并切换过去。
    pub(crate) fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 终端不依赖文件树：打开时默认收起侧栏，给终端让出宽度
        self.side_open = false;
        let view = self.new_terminal_session(window, cx);
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| matches!(tab.content, TabContent::Terminal { .. }))
        {
            if let TabContent::Terminal { sessions, active } = &mut self.tabs[index].content {
                sessions.push(view);
                *active = sessions.len() - 1;
            }
            if let Some(TabContent::Terminal { sessions, active }) =
                self.tabs.get(index).map(|tab| &tab.content)
            {
                let _ = (sessions, active);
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
            title: "终端".into(),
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

    /// 向终端标签页追加一个新会话（不切换标签页）。
    pub(crate) fn add_terminal_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.new_terminal_session(window, cx);
        if let Some(TabContent::Terminal { sessions, active }) = self
            .tabs
            .get_mut(self.active_tab)
            .map(|tab| &mut tab.content)
        {
            sessions.push(view);
            *active = sessions.len() - 1;
            cx.notify();
        } else {
            self.open_terminal(window, cx);
        }
    }

    pub(crate) fn jump_to_location(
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
        self.open_file(path, window, cx);
        if let Some(TabContent::Editor { state, .. }) =
            self.tabs.get(self.active_tab).map(|tab| &tab.content)
        {
            let state = state.clone();
            state.update(cx, |state, cx| {
                state.set_cursor_position(
                    gpui_component::input::Position::new(line as u32, 0),
                    window,
                    cx,
                );
            });
        }
    }

    /// 活动标签的主编辑器实体（普通编辑器或分屏左栏）。
    pub(crate) fn active_editor_entity(&self) -> Option<Entity<EditorState>> {
        match &self.tabs.get(self.active_tab)?.content {
            TabContent::Editor { state, .. } => Some(state.clone()),
            TabContent::SplitEditor { left, .. } => Some(left.clone()),
            _ => None,
        }
    }

    /// 当前活动编辑器标签的（状态、语言、路径、光标字节偏移、远端来源）。
    pub(crate) fn active_editor(&self, cx: &Context<Self>) -> Option<ActiveEditor> {
        let tab = self.tabs.get(self.active_tab)?;
        let (state, language) = match &tab.content {
            TabContent::Editor { state, language } => (state, *language),
            TabContent::SplitEditor {
                left,
                left_language,
                ..
            } => (left, *left_language),
            _ => return None,
        };
        let path = tab.path.clone()?;
        let offset = state.read(cx).cursor();
        Some((state.clone(), language, path, offset, tab.remote.clone()))
    }

    /// 活动编辑器的 LSP 端点（本地或远端）与文档 URI。
    pub(crate) fn active_lsp_endpoint(
        &self,
        language: LanguageKind,
        path: &Path,
        remote: Option<&RemoteTarget>,
    ) -> Option<(
        lsp_bridge::LspEndpoint,
        Option<async_channel::Receiver<()>>,
        String,
    )> {
        let kind = lsp_bridge::language_to_server(language)?;
        if let Some(target) = remote {
            let client = self.remote_lsp.get(&kind)?.clone();
            let ready = self.remote_lsp_ready.get(&kind).cloned();
            let root = self
                .remote
                .session
                .as_ref()
                .map(|session| session.connection.path.clone())
                .unwrap_or_else(|| target.connection.path.clone());
            let absolute = crate::remote::remote_absolute(&root, &target.relative);
            let uri = openstark_lsp::posix_path_to_uri(&absolute);
            Some((lsp_bridge::LspEndpoint::Remote(client), ready, uri))
        } else {
            let (client, ready, uri) = lsp_bridge::session_for_language(&self.lsp, language, path)?;
            Some((lsp_bridge::LspEndpoint::Local(client), Some(ready), uri))
        }
    }

    /// 生效的缩进宽度：工作区配置优先，否则全局默认。
    pub(crate) fn effective_tab_size(&self) -> usize {
        let config_tab = self.workspace.config().tab_size;
        if config_tab > 0 {
            config_tab.clamp(1, 8)
        } else {
            self.settings.editor.tab_size
        }
    }

    /// 生效的 LSP 覆盖：工作区非空项优先，其余沿用全局。
    pub(crate) fn effective_lsp(&self) -> crate::settings::LspSettings {
        self.workspace.config().merged_lsp(&self.settings.lsp)
    }

    /// 生效的终端 shell：工作区配置优先，否则全局。
    pub(crate) fn effective_terminal_shell(&self) -> String {
        let config_shell = self.workspace.config().terminal_shell.trim();
        if config_shell.is_empty() {
            self.settings.terminal.shell.trim().to_owned()
        } else {
            config_shell.to_owned()
        }
    }

    /// 新建文件 / 打开未知编码文件时的默认字符集与换行符（工作区配置优先）。
    pub(crate) fn default_file_encoding(&self) -> (String, String) {
        let config = self.workspace.config();
        let encoding = if config.encoding.trim().is_empty() {
            "UTF-8".to_owned()
        } else {
            config.encoding.trim().to_owned()
        };
        let eol = if config.eol.trim().is_empty() {
            "LF".to_owned()
        } else {
            config.eol.trim().to_owned()
        };
        (encoding, eol)
    }

    /// 文件使用的字符集：工作区内查工作区状态（相对路径），工作区外查全局兜底。
    pub(crate) fn encoding_hint_for(&self, path: &Path) -> String {
        if let Some(root) = self.workspace.root()
            && let Ok(relative) = path.strip_prefix(root)
        {
            let key = relative.to_string_lossy().replace('\\', "/");
            if let Some(encoding) = self.workspace.state().file_encodings.get(&key) {
                return encoding.clone();
            }
        }
        self.session
            .file_encodings
            .get(&path.to_string_lossy().replace('\\', "/"))
            .cloned()
            .unwrap_or_default()
    }

    /// 记住文件字符集：工作区内写应用数据目录的 `workspaces/<工作区标识>/state.toml`，工作区外写全局 session 兜底。
    pub(crate) fn remember_encoding_for(&mut self, path: &Path, encoding: &str) {
        if let Some(root) = self.workspace.root()
            && let Ok(relative) = path.strip_prefix(root)
        {
            let key = relative.to_string_lossy().replace('\\', "/");
            self.workspace
                .state_mut()
                .file_encodings
                .insert(key, encoding.to_owned());
            self.workspace.save_encoding_state();
            return;
        }
        self.session.file_encodings.insert(
            path.to_string_lossy().replace('\\', "/"),
            encoding.to_owned(),
        );
        self.persist_session();
    }

    /// 提示缺少语言服务器：同一语言只提示一次。
    pub(crate) fn notify_lsp_missing(&mut self, language: LanguageKind) {
        if self.lsp_missing_notified.contains(&language) {
            return;
        }
        self.lsp_missing_notified.push(language);
        self.show_toast("未检测到该语言的语言服务器");
    }

    /// 查找引用：请求 LSP `textDocument/references` 并以弹出列表展示。
    pub(crate) fn lsp_find_references(&mut self, cx: &mut Context<Self>) {
        let Some((state, language, path, offset, remote)) = self.active_editor(cx) else {
            self.show_toast("当前标签不是可编辑代码文件");
            cx.notify();
            return;
        };
        let Some((client, ready, uri)) = self.active_lsp_endpoint(language, &path, remote.as_ref())
        else {
            self.notify_lsp_missing(language);
            cx.notify();
            return;
        };
        let position = {
            let text = state.read(cx).text().clone();
            lsp_bridge::offset_to_lsp_position(&text, offset)
        };
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "position": position,
            "context": { "includeDeclaration": true },
        });
        let ready = ready.unwrap_or_else(|| async_channel::unbounded::<()>().1);
        cx.spawn(async move |this, cx| {
            let result =
                lsp_bridge::request_async(client, ready, "textDocument/references", params).await;
            let _ = this.update(cx, |shell, cx| {
                match result {
                    Ok(value) => {
                        let locations = lsp_bridge::parse_locations(&value);
                        if locations.is_empty() {
                            shell.show_toast("未找到引用");
                            shell.references = None;
                        } else {
                            shell.references = Some(locations);
                        }
                    }
                    Err(err) => shell.show_toast(format!("查找引用失败：{err}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// 格式化文档：请求 LSP `textDocument/formatting`，结果在渲染阶段应用。
    pub(crate) fn lsp_format_document(&mut self, cx: &mut Context<Self>) {
        let Some((state, language, path, _offset, remote)) = self.active_editor(cx) else {
            self.show_toast("当前标签不是可编辑代码文件");
            cx.notify();
            return;
        };
        let Some((client, ready, uri)) = self.active_lsp_endpoint(language, &path, remote.as_ref())
        else {
            self.notify_lsp_missing(language);
            cx.notify();
            return;
        };
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "options": {
                "tabSize": self.effective_tab_size().max(1),
                "insertSpaces": true,
            },
        });
        let ready = ready.unwrap_or_else(|| async_channel::unbounded::<()>().1);
        cx.spawn(async move |this, cx| {
            let result =
                lsp_bridge::request_async(client, ready, "textDocument/formatting", params).await;
            let _ = this.update(cx, |shell, cx| {
                match result {
                    Ok(value) => {
                        let edits = lsp_bridge::parse_text_edits(&value);
                        if edits.is_empty() {
                            shell.show_toast("无需格式化");
                        } else {
                            shell.pending_edits = Some((state, edits));
                        }
                    }
                    Err(err) => shell.show_toast(format!("格式化失败：{err}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// 重命名符号：打开输入弹层，确认后发 `textDocument/rename`。
    pub(crate) fn lsp_start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((state, language, path, offset, remote)) = self.active_editor(cx) else {
            self.show_toast("当前标签不是可编辑代码文件");
            cx.notify();
            return;
        };
        if lsp_bridge::language_to_server(language).is_none() {
            self.show_toast("当前语言不支持重命名");
            cx.notify();
            return;
        }
        let position = {
            let text = state.read(cx).text().clone();
            lsp_bridge::offset_to_lsp_position(&text, offset)
        };
        self.rename_target = Some((path, position));
        self.rename_remote = remote;
        self.open_prompt(
            "重命名符号（输入新名称）",
            "新名称",
            "",
            PromptAction::LspRename,
            window,
            cx,
        );
    }

    pub(crate) fn perform_rename(&mut self, new_name: String, cx: &mut Context<Self>) {
        let Some((path, position)) = self.rename_target.take() else {
            return;
        };
        let remote = self.rename_remote.take();
        let Some((state, language, _, _, _)) = self.active_editor(cx) else {
            return;
        };
        let Some((client, ready, uri)) = self.active_lsp_endpoint(language, &path, remote.as_ref())
        else {
            self.notify_lsp_missing(language);
            return;
        };
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "position": position,
            "newName": new_name,
        });
        let ready = ready.unwrap_or_else(|| async_channel::unbounded::<()>().1);
        let current_uri = uri.clone();
        cx.spawn(async move |this, cx| {
            let result =
                lsp_bridge::request_async(client, ready, "textDocument/rename", params).await;
            let _ = this.update(cx, |shell, _cx| match result {
                Ok(value) => match serde_json::from_value::<lsp_types::WorkspaceEdit>(value) {
                    Ok(edit) => {
                        if let Some(changes) = &edit.changes
                            && let Some((_, edits)) =
                                changes.iter().find(|(uri, _)| uri.as_str() == current_uri)
                        {
                            shell.pending_edits = Some((state.clone(), edits.clone()));
                        } else {
                            shell.show_toast("重命名未产生当前文档的修改");
                        }
                    }
                    Err(_) => shell.show_toast("重命名失败：服务器返回格式无法解析"),
                },
                Err(err) => shell.show_toast(format!("重命名失败：{err}")),
            });
        })
        .detach();
        cx.notify();
    }
}

pub(crate) const ACTIVITY_WIDTH: f32 = 52.;

pub(crate) const TABBAR_HEIGHT: f32 = 44.;

/// 界面字号基准（百分之一像素），由设置里的「界面字号」更新。
pub(crate) static UI_FONT_SIZE_CENTI: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(1300);

/// 按界面基准字号换算界面字号：以 13px 为基准做等量偏移，保持原有层级关系。
pub(crate) fn ui_px(design_px: f32) -> gpui::Pixels {
    let base = UI_FONT_SIZE_CENTI.load(std::sync::atomic::Ordering::Relaxed) as f32 / 100.;
    px(design_px + (base - 13.).clamp(-2., 3.))
}

/// 标签标题的最大宽度（超出省略）。
pub(crate) const TAB_MAX_TITLE_WIDTH: f32 = 200.;

/// 标签内除标题以外的固定宽度：左 10 / 右 4 内边距 + 间距 2 + 关闭按钮 20。
pub(crate) const TAB_CHROME_WIDTH: f32 = 10. + 4. + 2. + 20.;

/// 按界面字体实测单行文本宽度（px）。
pub(crate) fn measure_ui_text(
    window: &mut Window,
    text: &str,
    font: gpui::Font,
    font_size: gpui::Pixels,
) -> f32 {
    let run = gpui::TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(
        window
            .text_system()
            .layout_line(text, font_size, &[run], None)
            .width,
    )
}

/// 标签标题超出 `max_width` 时截断为「文件名前段…扩展名」：扩展名完整保留以便识别文件类型，
/// 截断位置按实际渲染宽度逐字符收紧，使省略号紧贴可用宽度右缘；放得下时原样返回。
pub(crate) fn fit_tab_title(
    window: &mut Window,
    label: &str,
    max_width: f32,
    font: gpui::Font,
    font_size: gpui::Pixels,
) -> String {
    if measure_ui_text(window, label, font.clone(), font_size) <= max_width {
        return label.to_owned();
    }
    let (stem, tail) = match label.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && !ext.is_empty()
                && !ext.contains(['/', '\\', ' '])
                && !stem.ends_with(['/', '\\']) =>
        {
            (stem, format!(".{ext}"))
        }
        _ => (label, "…".to_owned()),
    };
    let tail = format!("…{tail}");
    if measure_ui_text(window, &tail, font.clone(), font_size) > max_width {
        return tail;
    }
    let ends: Vec<usize> = stem
        .char_indices()
        .map(|(ix, ch)| ix + ch.len_utf8())
        .collect();
    // 二分找最长前缀：前缀 + 省略号 + 扩展名 不超过 max_width
    let (mut lo, mut hi) = (0usize, ends.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate = format!("{}{}", &stem[..ends[mid - 1]], tail);
        if measure_ui_text(window, &candidate, font.clone(), font_size) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    format!(
        "{}{}",
        &stem[..ends.get(lo.saturating_sub(1)).copied().unwrap_or(0)],
        tail
    )
}

/// 标签在标签栏中占用的宽度：实测标题宽度（上限 200px）+ 关闭按钮与内边距。
pub(crate) fn tab_occupancy(
    window: &mut Window,
    title: &str,
    dirty: bool,
    font_size: gpui::Pixels,
) -> f32 {
    let label = if dirty {
        format!("● {title}")
    } else {
        title.to_owned()
    };
    let font = gpui::Font::default();
    let measured = measure_ui_text(window, &label, font, font_size);
    // 标题上限 200px + 左 10 / 右 4 内边距 + 间距 6 + 关闭按钮区 2 / 20
    measured.min(TAB_MAX_TITLE_WIDTH) + 10. + 4. + 6. + 2. + 20.
}

/// 字体下拉的种类。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FontDropdown {
    /// 编辑器字体（等宽）。
    Editor,
    /// 界面字体（无衬线）。
    Ui,
}

/// 常见等宽字体家族名（用于从本机字体里筛出候选并与首选顺序对齐）。
pub(crate) const KNOWN_MONO_FAMILIES: [&str; 8] = [
    "JetBrains Mono",
    "Cascadia Code",
    "Cascadia Mono",
    "Consolas",
    "Fira Code",
    "Source Code Pro",
    "Courier New",
    "Lucida Console",
];

/// 默认等宽字体回退链：首选到兜底，按本机已安装顺序取第一个。
pub(crate) const DEFAULT_MONO_FALLBACKS: [&str; 3] =
    ["JetBrains Mono", "Cascadia Mono", "Consolas"];

/// 探测本机已安装的等宽字体：按 `KNOWN_MONO_FAMILIES` 的首选顺序排列，
/// 其余含 Mono/Code 的家族追加在后。所有名字都保证本机可解析。
pub(crate) fn detect_mono_fonts(cx: &App) -> Vec<String> {
    let installed = cx.text_system().all_font_names();
    let has = |family: &str| {
        installed
            .iter()
            .any(|name| name.eq_ignore_ascii_case(family))
    };
    let mut out: Vec<String> = Vec::new();
    for family in KNOWN_MONO_FAMILIES {
        if has(family) && !out.iter().any(|item| item.eq_ignore_ascii_case(family)) {
            out.push(family.to_owned());
        }
    }
    for name in &installed {
        let lower = name.to_ascii_lowercase();
        let looks_mono = lower.contains("mono") || lower.contains("code");
        // 排除可变字体变体与带字重后缀的家族，保持候选可读
        let is_variant = lower.contains("light")
            || lower.contains("semibold")
            || lower.contains("semilight")
            || lower.contains("extralight")
            || lower.contains("extrabold")
            || lower.contains("thin")
            || lower.contains("medium")
            || lower.contains(" italic")
            || lower.contains(" bold");
        if looks_mono && !is_variant && !out.iter().any(|item| item.eq_ignore_ascii_case(name)) {
            out.push(name.clone());
        }
    }
    out
}

/// 常见界面（无衬线）字体家族名，顺序即候选顺序（首项为系统默认的占位）。
pub(crate) const KNOWN_UI_FAMILIES: [&str; 7] = [
    "Segoe UI Variable Text",
    "Segoe UI",
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "PingFang SC",
    "Arial",
    "Tahoma",
];

/// 探测本机已安装的界面字体候选（保留顺序）。
pub(crate) fn detect_ui_fonts(cx: &App) -> Vec<String> {
    let installed = cx.text_system().all_font_names();
    KNOWN_UI_FAMILIES
        .iter()
        .filter(|family| {
            installed
                .iter()
                .any(|name| name.eq_ignore_ascii_case(family))
        })
        .map(|family| (*family).to_owned())
        .collect()
}

/// 本机首个可用默认等宽字体（未安装首选时回退到已安装字体）。
pub(crate) fn default_mono_font(cx: &App) -> String {
    let installed = cx.text_system().all_font_names();
    DEFAULT_MONO_FALLBACKS
        .iter()
        .find(|family| {
            installed
                .iter()
                .any(|name| name.eq_ignore_ascii_case(family))
        })
        .map(|family| (*family).to_owned())
        .or_else(|| {
            KNOWN_MONO_FAMILIES
                .iter()
                .find(|family| {
                    installed
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(family))
                })
                .map(|family| (*family).to_owned())
        })
        .unwrap_or_else(|| ".SystemUIFont".to_owned())
}

pub(crate) const STATUS_HEIGHT: f32 = 30.;

pub(crate) fn window_button(
    id: &'static str,
    area: WindowControlArea,
    icon: IconName,
    background: gpui::Hsla,
    icon_color: gpui::Hsla,
    hover_background: gpui::Hsla,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded_full()
        .bg(background)
        .text_color(icon_color)
        .window_control_area(area)
        .hover(move |style| style.bg(hover_background))
        .child(Icon::new(icon).with_size(px(12.)))
}

pub(crate) fn tool_button(
    id: impl Into<gpui::ElementId>,
    icon: IconName,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    tool_button_with_tip(id, icon, "", p, on_click)
}

/// 带中文悬停提示的工具按钮（`tip` 为空时不显示提示）。
pub(crate) fn tool_button_with_tip(
    id: impl Into<gpui::ElementId>,
    icon: IconName,
    tip: &'static str,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let button = div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|style| style.bg(p.surface3))
        .on_click(on_click)
        .child(Icon::new(icon).with_size(px(15.)));
    if tip.is_empty() {
        button
    } else {
        button.tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
    }
}

/// 括号匹配：返回光标处括号及匹配括号的 UTF-8 字节范围（无匹配时为空）。
pub(crate) fn bracket_match_ranges(
    text: &gpui_component::input::Rope,
    cursor: usize,
) -> Vec<std::ops::Range<usize>> {
    pub(crate) fn is_open(byte: u8) -> bool {
        matches!(byte, b'(' | b'[' | b'{')
    }
    pub(crate) fn is_close(byte: u8) -> bool {
        matches!(byte, b')' | b']' | b'}')
    }
    pub(crate) fn partner(byte: u8) -> u8 {
        match byte {
            b'(' => b')',
            b'[' => b']',
            b'{' => b'}',
            b')' => b'(',
            b']' => b'[',
            b'}' => b'{',
            other => other,
        }
    }
    let len = text.len();
    if len == 0 {
        return Vec::new();
    }
    // 光标可能位于括号前（开括号）或括号后（闭括号），两种都尝试
    let mut candidates: Vec<(usize, u8)> = Vec::new();
    if cursor < len
        && let Some(byte) = text.get_byte(cursor)
        && (is_open(byte) || is_close(byte))
    {
        candidates.push((cursor, byte));
    }
    if cursor > 0
        && let Some(byte) = text.get_byte(cursor - 1)
        && (is_open(byte) || is_close(byte))
    {
        candidates.push((cursor - 1, byte));
    }
    for (pos, byte) in candidates {
        let mut depth = 0i32;
        if is_open(byte) {
            let mut index = pos;
            while index < len {
                if let Some(current) = text.get_byte(index) {
                    if current == byte {
                        depth += 1;
                    } else if current == partner(byte) {
                        depth -= 1;
                        if depth == 0 {
                            return vec![pos..pos + 1, index..index + 1];
                        }
                    }
                }
                index += 1;
            }
        } else {
            let mut index = pos;
            loop {
                if let Some(current) = text.get_byte(index) {
                    if current == byte {
                        depth += 1;
                    } else if current == partner(byte) {
                        depth -= 1;
                        if depth == 0 {
                            return vec![index..index + 1, pos..pos + 1];
                        }
                    }
                }
                if index == 0 {
                    break;
                }
                index -= 1;
            }
        }
    }
    Vec::new()
}

pub(crate) fn file_type_icon(name: &str, p: Palette) -> gpui::Div {
    let lower = name.to_ascii_lowercase();
    let extension = lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    // 类型图标按扩展名归类（Ant Design 图标集）：文档、代码、配置、图片、音视频、压缩包、数据库等
    let ant = |name: &'static str| {
        Icon::empty().path(SharedString::from(format!("icons/ant/{name}.svg")))
    };
    let builtin = |icon: IconName| Icon::new(icon);
    let icon = match extension {
        "java" | "kt" | "kts" | "scala" | "groovy" | "clj" => builtin(IconName::FileCode),
        "rs" | "go" | "py" | "pyi" | "rb" | "php" | "cs" | "swift" | "lua" | "dart" | "m"
        | "mm" | "pl" | "r" | "jl" | "hs" | "ex" | "exs" | "erl" | "zig" | "nim" => {
            builtin(IconName::FileCode)
        }
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "svelte" => builtin(IconName::FileCode),
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => builtin(IconName::FileCode),
        "css" | "scss" | "sass" | "less" | "styl" | "pcss" => builtin(IconName::FileCode),
        "html" | "htm" | "xhtml" | "vue" | "ejs" | "hbs" | "pug" | "twig" => ant("file-html"),
        "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1" | "bat" | "cmd" | "awk" => {
            builtin(IconName::SquareTerminal)
        }
        "md" | "markdown" | "mdx" => ant("file-markdown"),
        "rst" | "adoc" | "org" | "tex" | "latex" | "txt" | "text" | "log" | "csv" | "tsv"
        | "rtf" => builtin(IconName::FileText),
        "pdf" => ant("file-pdf"),
        "doc" | "docx" | "dot" | "odt" => ant("file-word"),
        "xls" | "xlsx" | "xlsm" | "ods" | "numbers" => ant("file-excel"),
        "ppt" | "pptx" | "odp" | "keynote" => ant("file-ppt"),
        "json" | "jsonc" | "json5" | "xml" | "xsd" | "plist" | "toml" | "ini" | "cfg" | "conf"
        | "properties" | "yml" | "yaml" | "env" | "lock" => builtin(IconName::Braces),
        "sql" | "db" | "sqlite" | "sqlite3" | "mdb" => builtin(IconName::Database),
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "bmp" | "ico" | "tif" | "tiff"
        | "heic" | "avif" | "psd" | "ai" | "eps" | "raw" => builtin(IconName::FileImage),
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" => builtin(IconName::FileHeadphone),
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "flv" | "m4v" => {
            builtin(IconName::FilePlay)
        }
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "tgz" => {
            builtin(IconName::FileArchive)
        }
        "ttf" | "otf" | "woff" | "woff2" | "eot" => ant("font-size"),
        "dll" | "exe" | "so" | "dylib" | "bin" | "a" | "lib" | "o" | "obj" => {
            builtin(IconName::FileCog)
        }
        "gradle" | "mvn" | "cmake" | "mk" | "make" | "ninja" => builtin(IconName::FileCog),
        "gitignore" | "gitattributes" | "gitmodules" | "editorconfig" | "dockerignore"
        | "npmrc" | "nvmrc" => ant("file-protect"),
        "pem" | "crt" | "cer" | "key" | "p12" | "pfx" | "asc" | "gpg" => ant("file-protect"),
        "patch" | "diff" => builtin(IconName::FileDiff),
        _ => {
            if lower.ends_with("dockerfile") || lower.ends_with("makefile") {
                builtin(IconName::FileCog)
            } else if lower.ends_with("license") || lower.ends_with("readme") {
                builtin(IconName::FileText)
            } else {
                builtin(IconName::File)
            }
        }
    };
    div()
        .flex()
        .items_center()
        .text_color(p.fg_muted)
        .child(icon.with_size(px(14.)))
}

pub(crate) fn md_mode_button(
    id: &'static str,
    label: &'static str,
    active: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(8.))
        .py(px(2.))
        .rounded(px(6.))
        .text_size(ui_px(12.))
        .cursor_pointer()
        .bg(if active { p.surface3 } else { p.surface2 })
        .text_color(if active { p.fg } else { p.fg2 })
        .hover(move |style| style.text_color(p.fg))
        .on_click(on_click)
        .child(label)
}

/// 更新说明的轻量 Markdown 块（标题 / 列表项 / 段落 / 空行）。
pub(crate) enum MarkdownBlock {
    Heading(String),
    Item(String),
    Paragraph(String),
    Blank,
}

/// 解析 GitHub Release 正文：支持 `#` 标题、`-`/`*` 列表与普通段落，去掉常见标记。
pub(crate) fn parse_markdown_blocks(text: &str) -> Vec<MarkdownBlock> {
    let mut blocks = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            blocks.push(MarkdownBlock::Blank);
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("### ")
            .or_else(|| trimmed.strip_prefix("## "))
        {
            blocks.push(MarkdownBlock::Heading(strip_markdown(rest)));
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            blocks.push(MarkdownBlock::Heading(strip_markdown(rest)));
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            blocks.push(MarkdownBlock::Item(strip_markdown(rest)));
        } else {
            blocks.push(MarkdownBlock::Paragraph(strip_markdown(trimmed)));
        }
    }
    blocks
}

/// 去掉 Markdown 强调与反引号标记，保留纯文本。
pub(crate) fn strip_markdown(text: &str) -> String {
    text.replace("**", "").replace('`', "").replace("__", "")
}

/// 人类可读的文件大小（B / KB / MB / GB）。
pub(crate) fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.;
    let value = bytes as f64;
    if value < KB {
        format!("{bytes} B")
    } else if value < KB * KB {
        format!("{:.1} KB", value / KB)
    } else if value < KB * KB * KB {
        format!("{:.1} MB", value / (KB * KB))
    } else {
        format!("{:.2} GB", value / (KB * KB * KB))
    }
}

/// 千分位分隔的计数（如 1,204）。
pub(crate) fn format_count(count: usize) -> String {
    let text = count.to_string();
    let mut out = String::with_capacity(text.len() + text.len() / 3);
    for (index, ch) in text.chars().enumerate() {
        if index > 0 && (text.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// 当前进程内存占用：低于 10 GB 用 M，否则用 G 并保留两位小数。
pub(crate) fn app_memory_label() -> String {
    let bytes = current_process_memory_bytes();
    let mb = bytes as f64 / (1024. * 1024.);
    if mb >= 10. * 1024. {
        format!("{:.2} G", mb / 1024.)
    } else {
        format!("{mb:.1} M")
    }
}

/// 读取当前进程工作集大小（Windows）。
pub(crate) fn current_process_memory_bytes() -> u64 {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows::Win32::System::Threading::GetCurrentProcess;
        // SAFETY: 读取当前进程的内存计数，结构体在本调用内初始化。
        unsafe {
            let mut counters = PROCESS_MEMORY_COUNTERS {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                ..Default::default()
            };
            if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb).as_bool() {
                return counters.WorkingSetSize as u64;
            }
        }
        0
    }
    #[cfg(not(target_os = "windows"))]
    {
        0
    }
}

/// 本应用的进程映像名。
pub(crate) const APP_PROCESS_NAME: &str = "OpenStark.exe";

/// 本应用进程及其子进程（WebView2 渲染/GPU 进程、语言服务器等）的内存明细，
/// 返回（进程名 + PID, 工作集 MB），按占用降序。
pub(crate) fn process_memory_snapshot() -> Vec<(String, f32)> {
    #[cfg(target_os = "windows")]
    {
        use std::collections::HashSet;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        };
        use windows::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows::Win32::System::Threading::{
            GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };

        let mut out = Vec::new();
        // SAFETY: 快照句柄在函数结束前关闭，进程句柄逐个关闭。
        unsafe {
            let snapshot = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                Ok(handle) => handle,
                Err(_) => return out,
            };
            // 第一遍：收集进程树（pid, ppid, 名称），用于筛出本应用及其子孙进程
            let mut entries: Vec<(u32, u32, String)> = Vec::new();
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    entries.push((
                        entry.th32ProcessID,
                        entry.th32ParentProcessID,
                        String::from_utf16_lossy(&entry.szExeFile)
                            .trim_end_matches('\0')
                            .to_owned(),
                    ));
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);

            // 从当前进程向子进程扩散，得到本应用的进程集合
            let root_pid = {
                use windows::Win32::System::Threading::GetProcessId;
                GetProcessId(GetCurrentProcess())
            };
            let mut in_app: HashSet<u32> = HashSet::new();
            in_app.insert(root_pid);
            // 映像名匹配的也算（覆盖更新器/多实例）
            for (pid, _, name) in &entries {
                if name.eq_ignore_ascii_case(APP_PROCESS_NAME) {
                    in_app.insert(*pid);
                }
            }
            // 多层扩散
            for _ in 0..6 {
                for (pid, ppid, _) in &entries {
                    if in_app.contains(ppid) {
                        in_app.insert(*pid);
                    }
                }
            }

            for (pid, _, name) in &entries {
                if !in_app.contains(pid) {
                    continue;
                }
                if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, *pid) {
                    let mut counters = PROCESS_MEMORY_COUNTERS {
                        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                        ..Default::default()
                    };
                    if K32GetProcessMemoryInfo(process, &mut counters, counters.cb).as_bool() {
                        let mb = counters.WorkingSetSize as f32 / (1024. * 1024.);
                        if mb >= 0.1 {
                            out.push((format!("{name} · PID {pid}"), mb));
                        }
                    }
                    let _ = CloseHandle(process);
                }
            }
        }
        out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        out
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

/// 当前本地时间（HH:MM）。
pub(crate) fn local_time_hm() -> String {
    #[cfg(target_os = "windows")]
    {
        let time = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!("{:02}:{:02}", time.wHour, time.wMinute)
    }
    #[cfg(not(target_os = "windows"))]
    {
        "00:00".to_owned()
    }
}

/// 文件树中的 Git 状态标色（IDEA 风格）：修改蓝、未跟踪橙、新增绿、删除红。
pub(crate) fn git_status_color(letter: char, p: Palette) -> gpui::Hsla {
    match letter {
        'A' => p.success,
        'M' => p.accent_text,
        'D' => p.danger,
        'C' => p.danger,
        _ => p.warn,
    }
}
