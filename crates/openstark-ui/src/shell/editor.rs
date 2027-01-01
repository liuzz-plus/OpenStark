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

/// 界面字体：设置值优先；为空或本机未安装时按原型 v2 的回退链取首选已安装家族，
/// 都没有时用系统默认界面字体（`.SystemUIFont`）。
pub(crate) fn ui_font_family(settings: &Settings, available: &[String]) -> String {
    let configured = settings.appearance.ui_font_family.trim();
    if !configured.is_empty()
        && available
            .iter()
            .any(|name| name.eq_ignore_ascii_case(configured))
    {
        return configured.to_owned();
    }
    available.first().cloned().unwrap_or_default()
}

/// App 版界面字体解析：首次调用枚举本机字体并缓存。
pub(crate) fn ui_font_family_from_app(settings: &Settings, cx: &App) -> String {
    static CACHE: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let available = CACHE.get_or_init(|| detect_ui_fonts(cx));
    ui_font_family(settings, available)
}

/// 界面字体：SystemUIFont 或设置值，并带原型 v2 的 CJK 回退链。
pub(crate) fn ui_font(family: &str) -> gpui::Font {
    let family = if family.trim().is_empty() {
        ".SystemUIFont"
    } else {
        family.trim()
    };
    gpui::Font {
        family: family.into(),
        fallbacks: Some(gpui::FontFallbacks::from_fonts(vec![
            "Noto Sans SC".to_owned(),
            "PingFang SC".to_owned(),
            "SF Pro Text".to_owned(),
            "HarmonyOS Sans SC".to_owned(),
            "Segoe UI Variable Text".to_owned(),
            "Microsoft YaHei UI".to_owned(),
            "Microsoft YaHei".to_owned(),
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

/// 构造编辑器元素：应用字体家族（含 CJK 回退）、字号与行高（按文件类型覆盖优先），
/// 行号槽按原型 v2：行号 `--fg-muted` 12px、当前行 `--accent-text`。
pub(crate) fn editor_element(
    state: &Entity<EditorState>,
    settings: &Settings,
    path: Option<&Path>,
    available: &[String],
    default_family: &str,
    p: Palette,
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
    // 原型 v2 编辑器 gutter：内置行号关闭，由下方外壳层按原型绘制行号槽，
    // 编辑器本身只负责代码区（行高、语法高亮、诊断波浪线、补全/悬停浮层）。
    let gutter = gpui_component::input::GutterStyle::default()
        .with_line_number_color(p.fg_muted)
        .with_active_line_number_color(p.accent_text)
        .with_line_number_font_size(px(12.));
    let editor = Editor::new(state)
        .size_full()
        .appearance(false)
        .bordered(false)
        .font(editor_font(family))
        .text_size(px(font_size))
        .line_height(relative(line_height))
        .gutter_style(gutter);
    div()
        .relative()
        .size_full()
        .child(
            div()
                .size_full()
                .pl(px(GUTTER_SLOT_WIDTH + CODE_LEFT_PAD - EDITOR_TEXT_INSET))
                .child(editor),
        )
        .child(GutterOverlay {
            state: state.clone(),
            family: match over {
                Some(item) if !item.font_family.is_empty() => item.font_family.clone(),
                _ => editor_font_family(settings, available, default_family),
            },
            p,
            dark: p.bg.l < 0.5,
        })
}

/// 原型 v2 编辑器 gutter 尺寸：槽宽 50px（含 1px 右分隔线），行号 `12px` 在槽内右对齐，
/// 行号右侧留 10px 到分隔线，分隔线右侧 12px 是代码区起点。
/// 原型 v2 gutter 槽宽（含 1px 右分隔线）：50.34px；分隔线右侧 12px 为代码区左内边距。
const GUTTER_SLOT_WIDTH: f32 = 50.34;
const CODE_LEFT_PAD: f32 = 12.;
/// gpui-component 代码编辑器从外框左缘到代码文字起点的内置缩进：
/// 输入框左内边距 6px + 无行号时的 gutter 间隙 6px（实测 12.32px）。
const EDITOR_TEXT_INSET: f32 = 12.32;
const GUTTER_NUMBER_RIGHT: f32 = 10.;
const GUTTER_PAD_TOP: f32 = 8.;

/// 编辑器 gutter 叠加层：按原型 v2 绘制 gutter 槽（行号、右侧 1px 分隔线、诊断圆点）与
/// 当前行左侧 2px 强调色竖线。gpui-component 的 gutter 无法自定义这些细节，故用 canvas 叠加绘制，
/// 坐标从编辑器 `row_bounds` 读取，与代码区滚动保持同步。
#[derive(gpui::IntoElement)]
struct GutterOverlay {
    state: Entity<EditorState>,
    family: String,
    p: Palette,
    dark: bool,
}

impl gpui::RenderOnce for GutterOverlay {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let state = self.state;
        let family = self.family;
        let p = self.p;
        let dark = self.dark;
        gpui::canvas(
            move |bounds, window, cx: &mut App| {
                prepaint_gutter(bounds, &state, &family, p, window, cx)
            },
            move |bounds, prepaint, window, cx| {
                paint_gutter(bounds, prepaint, p, dark, window, cx);
            },
        )
        .absolute()
        .inset_0()
    }
}

/// 可见缓冲行：行号文本、是否为当前行、诊断最严重级别（1 错误 / 2 警告 / 3 信息）。
struct GutterRow {
    line: usize,
    active: bool,
    severity: Option<u8>,
}

struct GutterPrepaint {
    rows: Vec<GutterRow>,
    /// 各可见行顶部在画布内的 y（px，相对编辑器元素原点）。
    row_top: Vec<f32>,
    line_height: f32,
    /// 编辑器代码区起点相对画布左侧的 x（px）。
    text_x: f32,
    /// 行号字体家族（与代码区同族）。
    family: String,
}

fn prepaint_gutter(
    bounds: gpui::Bounds<gpui::Pixels>,
    state: &Entity<EditorState>,
    family: &str,
    _p: Palette,
    _window: &mut Window,
    cx: &mut App,
) -> GutterPrepaint {
    let _ = bounds;
    state.read_with(cx, |s, _| {
        let line_h = s.line_height().map(f32::from).unwrap_or(21.);
        let text_x = GUTTER_SLOT_WIDTH + CODE_LEFT_PAD;
        let cursor_row = s.cursor_position().line as usize;
        let visible = s.visible_row_range().unwrap_or(0..0);
        // 诊断圆点：按行号（1 起）取最严重级别（1 错误 / 2 警告 / 3 信息）。
        let mut severity_by_row: std::collections::HashMap<usize, u8> =
            std::collections::HashMap::new();
        if let Some(set) = s.diagnostics() {
            for entry in set.iter() {
                let row = gpui_component::RopeExt::offset_to_point(s.text(), entry.range.start).row;
                let sev = match entry.severity {
                    gpui_component::highlighter::DiagnosticSeverity::Error => 1,
                    gpui_component::highlighter::DiagnosticSeverity::Warning => 2,
                    gpui_component::highlighter::DiagnosticSeverity::Info => 3,
                    gpui_component::highlighter::DiagnosticSeverity::Hint => 4,
                };
                let slot = severity_by_row.entry(row).or_insert(sev);
                if sev < *slot {
                    *slot = sev;
                }
            }
        }
        let last_visible = visible.end.saturating_sub(1);
        let rows = visible
            .clone()
            .filter(|line| {
                *line <= last_visible && *line < gpui_component::RopeExt::lines_len(s.text())
            })
            .map(|line| GutterRow {
                line,
                active: line == cursor_row,
                severity: severity_by_row.get(&line).copied(),
            })
            .collect::<Vec<_>>();
        // 行顶部 y 取编辑器 `row_bounds`（与代码区同一坐标系）；行尚未布局时按行号推算。
        let row_top = rows
            .iter()
            .map(|row| {
                s.row_bounds(row.line).map_or_else(
                    || {
                        // 未布局回退：按行高与滚动位置推算。
                        let scroll = -f32::from(s.scroll_offset().y);
                        GUTTER_PAD_TOP + row.line as f32 * line_h + scroll
                    },
                    |b| f32::from(b.origin.y),
                )
            })
            .collect();
        GutterPrepaint {
            rows,
            row_top,
            line_height: line_h,
            text_x,
            family: family.to_owned(),
        }
    })
}

fn paint_gutter(
    bounds: gpui::Bounds<gpui::Pixels>,
    prepaint: GutterPrepaint,
    p: Palette,
    dark: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let origin = bounds.origin;
    let line_h = prepaint.line_height;
    // 编辑器元素原点本身就是内容区左上角；row_bounds 返回的是窗口坐标，
    // 因此这里先把每行顶部换算为相对画布 y。
    let to_local = |y: f32| gpui::px(y) - origin.y;
    // 当前行底色（原型 `.code .line.cur`：从代码区起点到右侧 28px 内边距，不含 gutter）。
    let code_x = origin.x + gpui::px(prepaint.text_x);
    let line_bg = crate::theme::active_line_background(dark);
    let line_right = bounds.right() - gpui::px(28.);
    for (row, top) in prepaint.rows.iter().zip(prepaint.row_top.iter()) {
        if row.active {
            let y = to_local(*top);
            window.paint_quad(gpui::fill(
                gpui::Bounds::new(
                    gpui::point(code_x, origin.y + y),
                    gpui::size(line_right - code_x, gpui::px(line_h)),
                ),
                line_bg,
            ));
        }
    }
    // gutter 槽背景与右侧分隔线（`color-mix(in oklab, var(--border) 60%, transparent)`）。
    let gutter_w = gpui::px(GUTTER_SLOT_WIDTH);
    let gutter_rect = gpui::Bounds::new(origin, gpui::size(gutter_w, bounds.size.height));
    window.paint_quad(gpui::fill(gutter_rect, p.bg));
    let divider = gpui::Bounds::new(
        gpui::point(origin.x + gutter_w - gpui::px(1.), origin.y),
        gpui::size(gpui::px(1.), bounds.size.height),
    );
    window.paint_quad(gpui::fill(divider, p.border.opacity(0.6)));

    // 行号字体：原型 `.gutter .ln` 与代码同族（等宽回退链），12px、行高 21px；
    // 当前行 `--accent-text` 且 600 字重。这里直接沿用 window 当前等宽字体。
    let number_font = editor_font(prepaint.family.clone());
    // 原型：无诊断圆点时行号右对齐到槽右缘 - 10px；有圆点时行号让出 6px 间距 + 约 5.3px 圆点位。
    const DOT_SPACE: f32 = 11.3;
    for (row, top) in prepaint.rows.iter().zip(prepaint.row_top.iter()) {
        // gutter 行号基线比编辑器行盒顶部晚 1px；当前行竖线则与行盒同高。
        let row_top = to_local(*top);
        let y = row_top - gpui::px(1.);
        let number_x = origin.x + gutter_w
            - gpui::px(
                GUTTER_NUMBER_RIGHT
                    + if row.severity.is_some() {
                        DOT_SPACE
                    } else {
                        0.
                    },
            );
        if row.active {
            // 当前行左侧 2px 强调色竖线（原型 `.line.cur` 的 inset 2px 左竖线，位于代码区行盒左缘）。
            let bar = gpui::Bounds::new(
                gpui::point(code_x, origin.y + row_top),
                gpui::size(gpui::px(2.), gpui::px(line_h)),
            );
            window.paint_quad(gpui::fill(bar, p.accent));
        }
        // 行号（右对齐到 gutter 槽右侧 - 10px）。
        let label: SharedString = (row.line + 1).to_string().into();
        let color = if row.active {
            p.accent_text
        } else {
            p.fg_muted
        };
        let weight = if row.active {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        };
        let run = gpui::TextRun {
            len: label.len(),
            font: gpui::Font {
                weight,
                ..number_font.clone()
            },
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window
            .text_system()
            .shape_line(label, gpui::px(12.), &[run], None);
        let x = number_x - shaped.width;
        let _ = shaped.paint(
            gpui::point(x, origin.y + y),
            gpui::px(line_h),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
        // 诊断圆点：行号右侧 6px，9px 直径（原型 `.ln.err::after` 的 `●` 9px）。
        if let Some(sev) = row.severity {
            let color = match sev {
                1 => p.danger,
                2 => p.warn,
                _ => p.fg_muted,
            };
            let dot = gpui::px(5.);
            let dot_bounds = gpui::Bounds::new(
                gpui::point(
                    number_x + gpui::px(6.),
                    origin.y + y + (gpui::px(line_h) - dot) / 2. + gpui::px(1.),
                ),
                gpui::size(dot, dot),
            );
            window.paint_quad(gpui::quad(
                dot_bounds,
                gpui::px(2.5),
                color,
                gpui::px(0.),
                gpui::transparent_black(),
                gpui::BorderStyle::Solid,
            ));
        }
    }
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
    // 语法高亮主题：原型 v2 的 --syn-* 配色；Theme::change 会重载默认主题，需在此重新写入。
    let highlight_theme = crate::theme::syntax_highlight_theme(dark);
    gpui_component::Theme::update(cx, |theme| {
        theme.highlight_theme = highlight_theme;
        theme.background = p.bg;
        theme.foreground = p.fg;
        theme.muted_foreground = p.fg_muted;
        theme.border = p.border;
        theme.selection = p.selection;
        theme.caret = p.accent;
        theme.accent = p.tint;
        theme.accent_foreground = p.accent_text;
        theme.primary = p.accent;
        theme.primary_foreground = gpui::white();
        theme.secondary = p.surface2;
        theme.secondary_foreground = p.fg;
        theme.secondary_hover = p.hover;
        theme.secondary_active = p.surface3;
        theme.input = p.border;
        theme.ring = p.accent;
        theme.title_bar = p.side_bg;
        theme.title_bar_border = p.border;
        theme.radius = px(5.);
        theme.radius_lg = px(7.);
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

pub(crate) const TABBAR_HEIGHT: f32 = 40.;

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

/// 标签内除标题以外的固定宽度：图标 14 + 间距 6 + 左 10 / 右 6 内边距 + 关闭按钮 18 + 描边 2。
pub(crate) const TAB_CHROME_WIDTH: f32 = 14. + 6. + 10. + 6. + 18. + 2.;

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
    // 标题上限 200px + 标签图标 14 + 间距 6 + 左 10 / 右 6 内边距 + 关闭按钮区 18 + 描边 2
    measured.min(TAB_MAX_TITLE_WIDTH) + 14. + 6. + 10. + 6. + 18. + 2.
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

/// 默认等宽字体回退链：首选到兜底，按本机已安装顺序取第一个（与原型 v2 `--font-mono` 一致）。
pub(crate) const DEFAULT_MONO_FALLBACKS: [&str; 4] = [
    "JetBrains Mono",
    "Cascadia Code",
    "Cascadia Mono",
    "Consolas",
];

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

/// 常见界面（无衬线）字体家族名，顺序即候选顺序，与原型 v2 `--font-ui` 一致。
pub(crate) const KNOWN_UI_FAMILIES: [&str; 8] = [
    "Noto Sans SC",
    "PingFang SC",
    "HarmonyOS Sans SC",
    "Segoe UI Variable Text",
    "Segoe UI",
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "Arial",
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

pub(crate) const STATUS_HEIGHT: f32 = 24.;

pub(crate) fn window_button(
    id: &'static str,
    area: WindowControlArea,
    icon: IconName,
    background: gpui::Hsla,
    icon_color: gpui::Hsla,
    hover_background: gpui::Hsla,
    hover_icon_color: gpui::Hsla,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(28.))
        .h(px(24.))
        .rounded(px(5.))
        .bg(background)
        .text_color(icon_color)
        .window_control_area(area)
        .hover(move |style| style.bg(hover_background).text_color(hover_icon_color))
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
    // 原型 v2 `.icon-btn`：26×26、圆角 8px、图标 14px、悬停 `--bg-hover`。
    let button = div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded(px(8.))
        .cursor_pointer()
        .text_color(p.fg_muted)
        .hover(move |style| style.bg(p.hover).text_color(p.fg))
        .on_click(on_click)
        .child(Icon::new(icon).with_size(px(14.)));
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

/// 标签左侧图标（原型 v2 `OS.tabIconHtml`）：文件标签用彩色文件类型图标，
/// Git / 终端 / 设置 / 数据库 / 浏览器等用对应的功能图标。
pub(crate) fn tab_icon_element(tab: &Tab, p: Palette) -> gpui::AnyElement {
    let ant = |name: &'static str, color: gpui::Hsla| {
        Icon::empty()
            .path(SharedString::from(format!("icons/ant/{name}.svg")))
            .with_size(px(14.))
            .text_color(color)
            .into_any_element()
    };
    match &tab.content {
        TabContent::GitCommit => ant("git-branch", p.fg_muted),
        TabContent::Terminal { .. } => ant("square-terminal", p.fg_muted),
        TabContent::Settings => ant("settings-2", p.fg_muted),
        TabContent::Database { .. } => ant("database", p.fg_muted),
        TabContent::Browser { .. } => ant("file-html", p.fg_muted),
        TabContent::Preview { kind, .. } => match kind {
            PreviewKind::Image => file_type_icon("x.png").into_any_element(),
            _ => file_type_icon(
                tab.path
                    .as_deref()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("note.md"),
            )
            .into_any_element(),
        },
        TabContent::Welcome => div().into_any_element(),
        TabContent::Editor { .. } | TabContent::SplitEditor { .. } => {
            let name = tab
                .path
                .as_deref()
                .and_then(|path| path.file_name())
                .and_then(|name| name.to_str())
                .unwrap_or(&tab.title);
            file_type_icon(name).into_any_element()
        }
    }
}

/// 统一文件夹图标（原型 v2 `OS.folderIcon`）：灰底圆角文件夹，源码根 / 测试根 / 排除目录 / .github 只改填充与描边色；
/// 展开与折叠只通过左侧箭头方向表示，不使用 folder-open / folder-closed 两种样式。
pub(crate) fn folder_icon(kind: FolderKind, p: Palette) -> gpui::Div {
    let (fill, stroke) = match kind {
        FolderKind::Source => (p.folder_source_fill, p.folder_source_stroke),
        FolderKind::Test => (p.folder_test_fill, p.folder_test_stroke),
        FolderKind::Excluded => (p.folder_excluded_fill, p.folder_excluded_stroke),
        FolderKind::Normal | FolderKind::Hidden | FolderKind::Github => {
            (p.folder_fill, p.folder_stroke)
        }
    };
    let fill_hex = to_hex(fill);
    let stroke_hex = to_hex(stroke);
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M1.5 4.2a1 1 0 0 1 1-1h3.1l1.2 1.2h6.7a1 1 0 0 1 1 1v6.3a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1Z" fill="{fill_hex}" stroke="{stroke_hex}" stroke-width="1.2" stroke-linejoin="round"/></svg>"##
    );
    let folder = div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(px(16.))
        .child(
            gpui::img(gpui::ImageSource::from(std::sync::Arc::new(
                gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()),
            )))
            .size(px(16.)),
        );
    if kind != FolderKind::Github {
        return folder;
    }
    // `.github` 目录右下角叠加 GitHub 徽标（原型 v2 `.tree-fbadge`：9px 圆形、白色图标、白描边）。
    folder.child(
        div()
            .absolute()
            .right(px(-3.))
            .bottom(px(-2.))
            .size(px(9.))
            .rounded_full()
            .bg(rgb_hex(0x64748b))
            .border_1()
            .border_color(p.bg)
            .flex()
            .items_center()
            .justify_center()
            .child(
                gpui::img(SharedString::from("icons/ant/github.svg"))
                    .size(px(6.))
                    .text_color(gpui::white()),
            ),
    )
}

/// `0xRRGGBB` → `Hsla`。
fn rgb_hex(value: u32) -> gpui::Hsla {
    gpui::rgb(value).into()
}

/// `Hsla` → `#rrggbb`（供需要内联 XML 颜色的 SVG 资源使用）。
pub(crate) fn to_hex(color: gpui::Hsla) -> String {
    let rgba = color.to_rgb();
    format!(
        "#{:02x}{:02x}{:02x}",
        (rgba.r.clamp(0., 1.) * 255.).round() as u8,
        (rgba.g.clamp(0., 1.) * 255.).round() as u8,
        (rgba.b.clamp(0., 1.) * 255.).round() as u8,
    )
}

/// 目录类型（原型 v2 `dirKind`）：决定文件夹图标颜色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderKind {
    /// 普通目录。
    Normal,
    /// 隐藏目录（`.xxx`）。
    Hidden,
    /// 源码根（`src/main/java` 及其下包）。
    Source,
    /// 测试根（`src/test/java`、`test`、`tests` 及其下）。
    Test,
    /// 排除目录（`target`、`node_modules`、`dist`、`build`、`.idea`、`data` 等）。
    Excluded,
    /// `.github`。
    Github,
}

/// 按相对路径与目录名判定目录类型（与原型 `dirKind` 规则一致）。
pub(crate) fn folder_kind(relative: &str, name: &str) -> FolderKind {
    let p = relative;
    let in_path = |prefix: &str| p == prefix || p.starts_with(&format!("{prefix}/"));
    if [
        "target",
        "node_modules",
        "dist",
        "build",
        ".idea",
        ".openidea",
        ".mvn",
        "data",
    ]
    .iter()
    .any(|prefix| in_path(prefix))
    {
        return FolderKind::Excluded;
    }
    if in_path(".github") {
        return FolderKind::Github;
    }
    if in_path("src/test/java") || in_path("test") || in_path("tests") {
        return FolderKind::Test;
    }
    if in_path("src/main/java") {
        return FolderKind::Source;
    }
    if name.starts_with('.') {
        return FolderKind::Hidden;
    }
    FolderKind::Normal
}

/// 彩色文件类型图标（`assets/icons/file-types/`，与原型 `OS.fileIcon` 同一张映射表）。
pub(crate) fn file_type_icon_name(name: &str) -> &'static str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = base.to_ascii_lowercase();
    if lower == "readme.md" || lower == "readme" {
        return "markdown";
    }
    if lower == "license" || lower == "license.md" {
        return "license";
    }
    if lower == "dockerfile" {
        return "docker";
    }
    if lower == "makefile" {
        return "makefile";
    }
    if lower == "pom.xml" {
        return "maven";
    }
    let extension = lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    match extension {
        "java" => "java-idea",
        "xml" => "xml",
        "md" | "markdown" | "mdx" => "markdown",
        "json" | "jsonc" | "json5" => "json",
        "html" | "htm" => "html",
        "css" => "css",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "ini" | "conf" | "config" | "properties" | "prop" | "cfg" | "env" => "settings",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "react",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "react",
        "py" => "python",
        "rs" => "rust",
        "go" => "go",
        "svg" => "svg",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" => "image",
        "log" => "log",
        "pdf" => "pdf",
        "zip" | "gz" | "rar" | "tar" | "7z" => "zip",
        "exe" => "exe",
        "dll" => "dll",
        "lock" => "lock",
        "key" | "pem" | "crt" | "cer" => "key",
        "ps1" => "powershell",
        "vue" => "vue",
        "gradle" => "gradle",
        "mvn" => "maven",
        "doc" | "docx" | "txt" => "document",
        "sql" | "sqlite" | "db" | "mdb" => "database",
        _ => "document",
    }
}

/// 彩色文件类型图标（15px，与原型 `fi` 一致）。
pub(crate) fn file_type_icon(name: &str) -> gpui::Div {
    let icon = file_type_icon_name(name);
    div()
        .flex()
        .items_center()
        .child(gpui::img(SharedString::from(format!("file-types/{icon}.svg"))).size(px(15.)))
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
        .h(px(24.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .text_size(ui_px(12.))
        .cursor_pointer()
        .when(active, |this| {
            this.bg(p.tint)
                .text_color(p.accent_text)
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!active, |this| this.text_color(p.fg_muted))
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
        'A' => p.git_added,
        'M' | 'R' => p.git_modified,
        'D' => p.git_deleted,
        'C' => p.git_conflict,
        '?' | 'U' => p.git_untracked,
        'I' => p.git_ignored,
        _ => p.git_untracked,
    }
}

impl AppShell {
    /// 括号匹配高亮：光标位于括号上或紧邻括号时高亮该括号与匹配括号。
    pub(super) fn sync_bracket_match(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return false;
        };
        let state = match &tab.content {
            TabContent::Editor { state, .. } => state.clone(),
            TabContent::SplitEditor { left, .. } => left.clone(),
            _ => return false,
        };
        let entity_id = state.entity_id();
        let cursor = state.read(cx).cursor();
        if let Some((last_cursor, _)) = self.bracket_marks.get(&entity_id)
            && *last_cursor == cursor
        {
            return false;
        }
        let text = state.read(cx).text().clone();
        let ranges = bracket_match_ranges(&text, cursor);
        let color = self.palette().find_bg;
        let decorations: Vec<gpui_component::input::RangeDecoration> = ranges
            .into_iter()
            .map(|range| {
                gpui_component::input::RangeDecoration::new(range)
                    .with_style(gpui_component::input::RangeDecorationStyle::Fill)
                    .with_color(color)
            })
            .collect();
        match self.bracket_marks.get_mut(&entity_id) {
            Some((last_cursor, collection)) => {
                *last_cursor = cursor;
                collection.set(decorations, cx);
            }
            None => {
                let collection = state.update(cx, |state, cx| {
                    state.create_range_decorations_collection(decorations, cx)
                });
                self.bracket_marks.insert(entity_id, (cursor, collection));
            }
        }
        true
    }
}

impl AppShell {
    pub(super) fn apply_lsp_diagnostics(&mut self, cx: &mut Context<Self>) {
        let editors: Vec<(Entity<EditorState>, String, bool)> = self
            .tabs
            .iter()
            .filter_map(|tab| match &tab.content {
                TabContent::Editor { state, .. } => {
                    if let Some(target) = &tab.remote {
                        Some((state.clone(), self.remote_uri_for_target(target), true))
                    } else {
                        let path = tab.path.as_ref()?;
                        Some((state.clone(), openstark_lsp::path_to_uri(path), false))
                    }
                }
                _ => None,
            })
            .collect();
        let mut active_summary = (0, 0, String::new());
        let active_state = self
            .tabs
            .get(self.active_tab)
            .and_then(|tab| match &tab.content {
                TabContent::Editor { state, .. } => Some(state.entity_id()),
                TabContent::SplitEditor { left, .. } => Some(left.entity_id()),
                _ => None,
            });
        for (state, uri, remote) in editors {
            let diagnostics = if remote {
                self.remote_diagnostics
                    .get(&uri)
                    .cloned()
                    .unwrap_or_default()
            } else {
                self.lsp.diagnostics(&uri).to_vec()
            };
            if active_state == Some(state.entity_id()) {
                let mut errors = 0usize;
                let mut warnings = 0usize;
                let mut first = String::new();
                for diagnostic in &diagnostics {
                    match diagnostic.severity {
                        Some(lsp_types::DiagnosticSeverity::ERROR) => {
                            errors += 1;
                            if first.is_empty() {
                                first = diagnostic.message.clone();
                            }
                        }
                        Some(lsp_types::DiagnosticSeverity::WARNING) => {
                            warnings += 1;
                            if first.is_empty() {
                                first = diagnostic.message.clone();
                            }
                        }
                        _ => {}
                    }
                }
                active_summary = (errors, warnings, first);
            }
            lsp_bridge::diagnostics_for_state(&state, &diagnostics, cx);
        }
        self.active_diagnostics = active_summary;
    }
}

impl AppShell {
    /// 后台轮询：LSP 诊断、远端 LSP、预览滚动同步、括号匹配、浮动通知过期、大纲与远端文件刷新。
    pub(super) fn start_lsp_poll(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let updated = this.update(cx, |shell, cx| {
                    if shell.lsp.poll() {
                        shell.apply_lsp_diagnostics(cx);
                        cx.notify();
                    }
                    shell.settings_lsp_statuses = shell
                        .lsp
                        .statuses()
                        .into_iter()
                        .map(|(kind, running)| {
                            let failure = shell.lsp.failure(kind).unwrap_or("").to_owned();
                            (kind, running, failure)
                        })
                        .collect();
                    if shell.poll_remote_lsp(cx) {
                        cx.notify();
                    }
                    if shell.sync_preview_scroll_to_editor(cx) {
                        cx.notify();
                    }
                    if shell.sync_bracket_match(cx) {
                        cx.notify();
                    }
                    if shell.sync_bracket_match(cx) {
                        cx.notify();
                    }
                    if shell.sync_preview_wikilinks(cx) {
                        cx.notify();
                    }
                    if shell.sync_preview_external_links(cx) {
                        cx.notify();
                    }
                    if shell.expire_toast() {
                        cx.notify();
                    }
                    if shell.panel == Panel::Outline && shell.side_open {
                        let before = shell.outline_symbols.len();
                        shell.outline_path = None;
                        shell.refresh_outline(cx);
                        if shell.outline_symbols.len() != before {
                            cx.notify();
                        }
                    }
                    if shell.remote_fs_dirty {
                        let now = std::time::Instant::now();
                        let due = shell
                            .remote_fs_last_reload
                            .is_none_or(|at| now.duration_since(at) > Duration::from_millis(300));
                        if due {
                            shell.remote_fs_dirty = false;
                            shell.remote_fs_last_reload = Some(now);
                            shell.reload_remote_tree(cx);
                            shell.refresh_remote_git(cx);
                        }
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}

impl AppShell {
    /// LSP 查找引用结果弹层。
    pub(super) fn render_references_popup(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let locations = self.references.clone()?;
        let mut list = div()
            .id("references-list")
            .flex()
            .flex_col()
            .gap(px(2.))
            .max_h(px(360.))
            .overflow_y_scroll();
        for (index, location) in locations.iter().enumerate() {
            let path = lsp_bridge::uri_to_path(location.uri.as_str()).unwrap_or_default();
            let line = location.range.start.line as usize;
            let col = location.range.start.character as usize;
            let label = format!(
                "{}:{}:{}",
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| location.uri.as_str().to_owned()),
                line + 1,
                col + 1
            );
            list = list.child(
                div()
                    .id(("reference-item", index))
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_size(ui_px(12.))
                    .hover(move |style| style.bg(p.hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.references = None;
                        this.jump_to_location(path.clone(), line, window, cx);
                        if let Some(TabContent::Editor { state, .. }) =
                            this.tabs.get(this.active_tab).map(|tab| &tab.content)
                        {
                            let state = state.clone();
                            state.update(cx, |state, cx| {
                                state.set_cursor_position(
                                    gpui_component::input::Position::new(line as u32, col as u32),
                                    window,
                                    cx,
                                );
                            });
                        }
                        cx.notify();
                    }))
                    .child(label),
            );
        }
        let references_panel = div()
            .id("references-backdrop")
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
                cx.listener(|this, _, _, cx| {
                    this.references = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .w(px(520.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(px(7.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("查找引用（{}）", locations.len())),
                    )
                    .child(list),
            );
        Some(references_panel.into_any_element())
    }
}
