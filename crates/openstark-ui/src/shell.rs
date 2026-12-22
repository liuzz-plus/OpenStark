//! 应用外壳：沉浸式无标题栏，标签栏即顶栏；左侧 60px 应用工具栏 + 248px 侧栏 +
//! 主区（标签栏 / 面包屑 / 编辑区或面板 / 状态栏）。

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    PathPromptOptions, Render, SharedString, Stateful, Subscription, Window, WindowAppearance,
    WindowControlArea, div, px,
};
use gpui_component::input::{
    Editor, EditorState, Input, InputEvent, InputState, TabSize, Textarea, TextareaState,
};
use gpui_component::{Icon, Sizable, h_flex};
use gpui_kit_assets::IconName;
use openstark_editor_core::LanguageKind;
use openstark_git::DiffLineKind;
use openstark_preview::markdown::{self, PreviewKind};
use openstark_search::{CancelFlag, SearchHit, SearchOptions};

use crate::actions::{
    CloseTab, CommandPalette, FindReferences, FormatDocument, GitCommitWindow, NewFile,
    NewTerminal, NextTab, OpenFolder, OpenSettings, PrevTab, QuickOpen, RenameSymbol, SaveFile,
    ToggleFocusMode, ToggleSidebar,
};
use crate::lsp_bridge::{self, LspManager};
use crate::preview::PreviewView;
use crate::settings::{Settings, ThemePreference};
use crate::terminal::TerminalView;
use crate::theme::Palette;
use crate::workspace::{QuickOpenItem, Workspace, fuzzy_score};

/// 左侧面板。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// 资源管理器。
    Files,
    /// 搜索。
    Search,
    /// 源代码管理。
    Git,
    /// 知识库（阶段 2）。
    Knowledge,
    /// 远程资源管理器（阶段 2）。
    Remote,
}

impl Panel {
    const ALL: [Panel; 5] = [
        Panel::Files,
        Panel::Search,
        Panel::Git,
        Panel::Knowledge,
        Panel::Remote,
    ];

    fn title(self) -> &'static str {
        match self {
            Panel::Files => "资源管理器",
            Panel::Search => "搜索",
            Panel::Git => "源代码管理",
            Panel::Knowledge => "知识库",
            Panel::Remote => "远程资源管理器",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Panel::Files => IconName::Folder,
            Panel::Search => IconName::Search,
            Panel::Git => IconName::GitBranch,
            Panel::Knowledge => IconName::BookOpen,
            Panel::Remote => IconName::Server,
        }
    }
}

/// 标签页内容类型。
pub enum TabContent {
    /// 可编辑的文件源码。
    Editor {
        /// 编辑器组件状态。
        state: Entity<EditorState>,
        /// 语言。
        language: LanguageKind,
    },
    /// 预览（Markdown / HTML / 图片）。
    Preview {
        /// WebView2 预览视图。
        view: Entity<PreviewView>,
        /// 预览类型。
        kind: PreviewKind,
        /// 图片预览的缩放倍数。
        zoom: f32,
    },
    /// 内置终端（左侧会话列表 + 右侧终端内容区，可拖拽调整列表宽度）。
    Terminal {
        /// 会话列表。
        sessions: Vec<Entity<TerminalView>>,
        /// 当前激活的会话下标。
        active: usize,
    },
    /// 应用内设置页。
    Settings,
    /// Git 提交窗口。
    GitCommit,
    /// 欢迎页（未打开文件时的空态）。
    Welcome,
}

/// 一个标签页。
pub struct Tab {
    /// 稳定标识。
    pub id: usize,
    /// 标签标题。
    pub title: String,
    /// 关联的文件路径（编辑器与预览；设置/终端/欢迎页为 None）。
    pub path: Option<PathBuf>,
    /// 文件是否未保存。
    pub dirty: bool,
    /// 内容。
    pub content: TabContent,
}

/// 覆盖层（命令面板 / 快速打开）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMode {
    /// 命令面板。
    Command,
    /// 快速打开文件。
    QuickOpen,
    /// 未打开覆盖层。
    None,
}

#[derive(Clone, Copy)]
struct CommandEntry {
    label: &'static str,
    shortcut: &'static str,
    action: CommandAction,
}

impl CommandEntry {
    fn new(label: &'static str, shortcut: &'static str, action: CommandAction) -> Self {
        Self {
            label,
            shortcut,
            action,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommandAction {
    OpenFolder,
    Save,
    SearchPanel,
    ToggleFocusMode,
    ToggleSidebar,
    ToggleTheme,
    NewTerminal,
    GitCommit,
    OpenSettings,
    About,
}

/// 侧栏搜索状态。
#[derive(Default)]
pub struct SearchPanelState {
    query: SharedString,
    case_sensitive: bool,
    regex: bool,
    whole_word: bool,
    hits: Vec<SearchHit>,
    searching: bool,
    cancel: Option<CancelFlag>,
    feedback: Option<String>,
}

/// Git 提交窗口状态。
#[derive(Default)]
pub struct GitCommitState {
    selected_tab: usize,
    message: SharedString,
    diff: Option<openstark_git::FileDiff>,
    changes: Vec<openstark_git::Change>,
    /// 勾选待提交的文件（相对路径）。
    checked: std::collections::HashSet<String>,
    /// 是否并排 Diff。
    side_by_side: bool,
    selected_file: Option<String>,
    branch: String,
    branches: Vec<openstark_git::BranchInfo>,
    branch_popover: bool,
    log: Vec<openstark_git::CommitInfo>,
    stashes: Vec<openstark_git::StashInfo>,
    feedback: Option<String>,
    root: Option<PathBuf>,
    loaded: bool,
}

/// 输入弹层（新建文件/文件夹、重命名、新建分支）。
#[derive(Debug, Clone)]
enum PromptAction {
    NewFile,
    NewFolder,
    Rename(PathBuf),
    NewBranch,
    LspRename,
    Shortcut(crate::settings::ShortcutAction),
}

/// 轻量输入弹层的状态。
#[derive(Debug, Clone)]
struct InputPrompt {
    title: &'static str,
    action: PromptAction,
}

/// 应用外壳视图。
pub struct AppShell {
    dark: bool,
    settings: Settings,
    data_dir: Option<PathBuf>,
    workspace: Workspace,
    tabs: Vec<Tab>,
    active_tab: usize,
    next_tab_id: usize,
    panel: Panel,
    side_open: bool,
    focus_mode: bool,
    focus_handle: FocusHandle,
    overlay: OverlayMode,
    overlay_query: Entity<InputState>,
    overlay_selected: usize,
    quick_items: Vec<QuickOpenItem>,
    menu_open: bool,
    search_query: Entity<InputState>,
    search_replace: Entity<InputState>,
    search: SearchPanelState,
    git: GitCommitState,
    git_message: Entity<TextareaState>,
    git_branch_filter: Entity<InputState>,
    prompt_input: Entity<InputState>,
    prompt_state: Option<InputPrompt>,
    lsp: LspManager,
    toast: Option<String>,
    subscriptions: Vec<Subscription>,
    pending_open: Option<PathBuf>,
    /// LSP 查找引用结果列表（弹出面板）。
    references: Option<Vec<lsp_types::Location>>,
    /// 重命名目标：文件路径与光标位置（UTF-16）。
    rename_target: Option<(PathBuf, lsp_types::Position)>,
    /// 待应用的格式化 / 重命名结果（在渲染阶段用 Window 应用）。
    pending_edits: Option<(Entity<EditorState>, Vec<lsp_types::TextEdit>)>,
}

impl AppShell {
    /// 创建外壳视图并聚焦窗口根节点（接收快捷键）。
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let data_dir = std::env::var_os("OPENSTARK_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()))
                    .map(|dir| dir.join("data"))
            });
        let settings = data_dir.as_deref().map(Settings::load).unwrap_or_default();
        let system_dark = matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let dark = settings.appearance.theme.is_dark(system_dark);
        let theme_mode = if dark {
            gpui_component::ThemeMode::Dark
        } else {
            gpui_component::ThemeMode::Light
        };
        gpui_component::Theme::change(theme_mode, Some(window), cx);
        apply_editor_theme(dark, cx);
        apply_editor_font(&settings, cx);

        let overlay_query = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("输入命令或文件名…")
                .clean_on_escape()
        });
        let search_query = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("查找…")
                .clean_on_escape()
        });
        let search_replace = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("替换为…")
                .clean_on_escape()
        });
        let git_message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("提交信息")
                .rows(4)
        });
        let git_branch_filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("搜索分支与操作…")
                .clean_on_escape()
        });

        let prompt_input = cx.new(|cx| InputState::new(window, cx).placeholder(""));

        let mut shell = Self {
            dark,
            settings,
            data_dir,
            workspace: Workspace::new(),
            tabs: Vec::new(),
            active_tab: 0,
            next_tab_id: 1,
            panel: Panel::Files,
            side_open: true,
            focus_mode: false,
            focus_handle,
            overlay: OverlayMode::None,
            overlay_query,
            overlay_selected: 0,
            quick_items: Vec::new(),
            menu_open: false,
            search_query,
            search_replace,
            search: SearchPanelState::default(),
            git: GitCommitState::default(),
            git_message,
            git_branch_filter,
            prompt_input,
            prompt_state: None,
            lsp: LspManager::new(),
            toast: None,
            subscriptions: Vec::new(),
            pending_open: None,
            references: None,
            rename_target: None,
            pending_edits: None,
        };
        shell.tabs.push(Tab {
            id: 0,
            title: "欢迎".into(),
            path: None,
            dirty: false,
            content: TabContent::Welcome,
        });
        shell.active_tab = 0;
        shell.subscribe_inputs(window, cx);
        shell.start_lsp_poll(cx);
        // 命令行参数：`OpenStark <文件夹或文件>`
        if let Some(arg) = std::env::args().nth(1) {
            let path = PathBuf::from(arg);
            if path.is_dir() {
                shell.open_folder(path, cx);
            } else if path.is_file() {
                if let Some(parent) = path.parent() {
                    shell.open_folder(parent.to_path_buf(), cx);
                }
                shell.pending_open = Some(path);
            }
        }
        shell
    }

    /// 设置工作区根目录并加载文件树。
    pub fn open_folder(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.workspace = Workspace::open(&root);
        self.lsp.set_root(Some(root.clone()));
        self.git.root = Some(root);
        self.git.loaded = false;
        self.panel = Panel::Files;
        self.side_open = true;
        self.refresh_git(cx);
        self.start_workspace_watch(cx);
        cx.notify();
    }

    fn palette(&self) -> Palette {
        Palette::for_dark(self.dark)
    }

    /// 仅让当前激活标签的预览子窗口可见，避免 WebView2 遮挡其它标签内容。
    fn sync_preview_visibility(&self, cx: &mut Context<Self>) {
        let active = self.active_tab;
        for (i, tab) in self.tabs.iter().enumerate() {
            if let TabContent::Preview { view, .. } = &tab.content {
                let visible = i == active;
                view.update(cx, |view, _| view.set_active(visible));
            }
        }
    }

    fn subscribe_inputs(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let sub = cx.subscribe(
            &self.overlay_query,
            |this: &mut Self, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.overlay_changed(cx);
                }
                InputEvent::PressEnter { .. } => {
                    this.execute_overlay(cx);
                }
                _ => {}
            },
        );
        self.subscriptions.push(sub);
        let prompt_sub = cx.subscribe(
            &self.prompt_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.confirm_prompt(cx);
                }
            },
        );
        self.subscriptions.push(prompt_sub);
    }

    fn start_lsp_poll(&mut self, cx: &mut Context<Self>) {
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
                    if shell.sync_preview_scroll_to_editor(cx) {
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// 预览页滚动 → 反向同步对应的源编辑器（按滚动比例映射到编辑器内容高度）。
    fn sync_preview_scroll_to_editor(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return false;
        };
        let (view, preview_path) = match &tab.content {
            TabContent::Preview { view, .. } => (view.clone(), tab.path.clone()),
            _ => return false,
        };
        let Some((scroll_top, scroll_height, client_height)) = view.read(cx).take_scroll_report()
        else {
            return false;
        };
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

    fn apply_lsp_diagnostics(&mut self, cx: &mut Context<Self>) {
        let editors: Vec<(Entity<EditorState>, String)> = self
            .tabs
            .iter()
            .filter_map(|tab| match &tab.content {
                TabContent::Editor { state, .. } => {
                    let path = tab.path.as_ref()?;
                    Some((state.clone(), openstark_lsp::path_to_uri(path)))
                }
                _ => None,
            })
            .collect();
        for (state, uri) in editors {
            let diagnostics = self.lsp.diagnostics(&uri).to_vec();
            lsp_bridge::diagnostics_for_state(&state, &diagnostics, cx);
        }
    }

    fn start_workspace_watch(&mut self, cx: &mut Context<Self>) {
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

    fn commands(&self) -> Vec<CommandEntry> {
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
            CommandEntry::new(
                "Git：打开提交窗口",
                "Ctrl+Shift+K",
                CommandAction::GitCommit,
            ),
            CommandEntry::new("设置：打开设置", "Ctrl+,", CommandAction::OpenSettings),
            CommandEntry::new("帮助：关于 OpenStark", "", CommandAction::About),
        ]
    }

    fn filter_commands(&self, query: &str) -> Vec<CommandEntry> {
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

    fn open_overlay(&mut self, mode: OverlayMode, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = mode;
        self.overlay_selected = 0;
        self.overlay_query.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        if mode == OverlayMode::QuickOpen {
            self.quick_items = self.workspace.fuzzy_files("");
        }
        cx.notify();
    }

    fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = OverlayMode::None;
        self.overlay_query.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.focus_editor(window, cx);
        cx.notify();
    }

    fn focus_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(TabContent::Editor { state, .. }) =
            self.tabs.get(self.active_tab).map(|tab| &tab.content)
        {
            let state = state.clone();
            state.update(cx, |state, cx| state.focus(window, cx));
        } else {
            self.focus_handle.focus(window, cx);
        }
    }

    fn overlay_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.overlay_query.read(cx).value().to_string();
        match self.overlay {
            OverlayMode::QuickOpen => {
                self.quick_items = self.workspace.fuzzy_files(&query);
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

    fn execute_overlay(&mut self, cx: &mut Context<Self>) {
        match self.overlay {
            OverlayMode::QuickOpen => {
                if let Some(item) = self.quick_items.get(self.overlay_selected).cloned() {
                    self.overlay = OverlayMode::None;
                    self.pending_open = Some(item.path);
                }
            }
            OverlayMode::Command => {
                let query = self.overlay_query.read(cx).value().to_string();
                let commands = self.filter_commands(&query);
                if let Some(entry) = commands.get(self.overlay_selected) {
                    let action = entry.action;
                    self.overlay = OverlayMode::None;
                    self.run_command(action, cx);
                }
            }
            OverlayMode::None => {}
        }
        cx.notify();
    }

    fn run_command(&mut self, action: CommandAction, cx: &mut Context<Self>) {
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
            CommandAction::About => {
                self.show_toast("OpenStark 0.1.0 — 个人自用 Windows 代码编辑器");
            }
        }
        cx.notify();
    }

    fn set_theme_preference(&mut self, preference: ThemePreference, cx: &mut Context<Self>) {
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
        }
        cx.notify();
    }

    fn persist_settings(&self) {
        if let Some(data_dir) = &self.data_dir {
            let _ = self.settings.save(data_dir);
        }
    }

    fn show_toast(&mut self, message: impl Into<String>) {
        self.toast = Some(message.into());
    }
}

/// 把编辑器字号应用到 gpui-component 主题。
fn apply_editor_font(settings: &Settings, cx: &mut App) {
    let size = px(settings.editor.font_size.clamp(9.0, 28.0));
    gpui_component::Theme::update(cx, |theme| {
        theme.mono_font_size = size;
    });
}

/// 把主题设置应用到 gpui-component 的编辑器配色。
fn apply_editor_theme(dark: bool, cx: &mut App) {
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
    // ---- 文件与标签 ----

    fn prompt_open_folder(&mut self, cx: &mut Context<Self>) {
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
                    shell.open_folder(root, cx);
                });
            }
        })
        .detach();
    }

    /// 打开文件到编辑器标签（已打开则切换）。
    pub fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.tabs.iter().position(|tab| {
            tab.path.as_deref() == Some(path.as_path())
                && matches!(tab.content, TabContent::Editor { .. })
        }) {
            self.active_tab = index;
            self.sync_preview_visibility(cx);
            self.focus_editor(window, cx);
            cx.notify();
            return;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            self.show_toast(format!("无法打开文件：{}", path.display()));
            cx.notify();
            return;
        };
        let language = LanguageKind::from_path(&path);
        let title = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let editor_settings = self.settings.editor.clone();
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language.highlighter_name())
                .tab_size(TabSize {
                    tab_size: editor_settings.tab_size.max(1),
                    hard_tabs: false,
                })
                .soft_wrap(editor_settings.word_wrap)
                .folding(true)
                .line_number(true)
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
        if let Some((kind, _uri)) = lsp_bridge::sync_document_open(
            &mut self.lsp,
            language,
            &path,
            &text,
            &self.settings.lsp,
        ) && let Some((client, ready)) = lsp_bridge::server_handle(&self.lsp, kind)
        {
            lsp_bridge::install_providers(&state, client, ready, path.clone(), cx);
        } else if let Some(kind) = lsp_bridge::language_to_server(language)
            && let Some(reason) = self.lsp.failure(kind)
        {
            self.show_toast(format!("{}：{reason}", kind.display_name()));
        }

        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab {
            id,
            title,
            path: Some(path),
            dirty: false,
            content: TabContent::Editor { state, language },
        });
        self.active_tab = self.tabs.len() - 1;
        self.sync_preview_visibility(cx);
        cx.notify();
    }

    fn save_active(&mut self, cx: &mut Context<Self>) {
        self.save_tab(self.active_tab, cx);
    }

    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() || self.tabs.len() <= 1 {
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

    fn force_close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() || self.tabs.len() <= 1 {
            return;
        }
        let tab = self.tabs.remove(index);
        // 通知 LSP 关闭文档
        if let (Some(path), TabContent::Editor { language, .. }) = (tab.path, &tab.content)
            && let Some(kind) = lsp_bridge::language_to_server(*language)
        {
            self.lsp.did_close(kind, &path);
        }
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if self.active_tab > index {
            self.active_tab -= 1;
        }
        self.sync_preview_visibility(cx);
        cx.notify();
    }

    fn save_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        let Some(path) = tab.path.clone() else {
            return;
        };
        let TabContent::Editor { state, .. } = &tab.content else {
            return;
        };
        let text = state.read(cx).text().to_string();
        match std::fs::write(&path, text) {
            Ok(()) => {
                tab.dirty = false;
                if let Some(name) = path.file_name() {
                    tab.title = name.to_string_lossy().into_owned();
                }
                self.show_toast(format!("已保存 {}", path.display()));
            }
            Err(err) => self.show_toast(format!("保存失败：{err}")),
        }
        cx.notify();
    }

    fn switch_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        self.active_tab = index;
        self.sync_preview_visibility(cx);
        self.focus_editor(window, cx);
        cx.notify();
    }

    // ---- 预览标签 ----

    fn open_preview_for_path(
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
            dirty: false,
            content: TabContent::Preview {
                view,
                kind,
                zoom: 1.0,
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

    // ---- 终端 ----

    fn new_terminal_session(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TerminalView> {
        let view = cx.new(|cx| {
            let view = TerminalView::new(110, 30);
            view.spawn_refresh(cx);
            view
        });
        view.update(cx, |view, cx| view.focus(window, cx));
        view
    }

    /// 打开终端标签页；已存在终端标签时追加会话并切换过去。
    fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
            dirty: false,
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
    fn add_terminal_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    // ---- 设置与 Git 提交标签 ----

    fn open_settings_tab(&mut self, cx: &mut Context<Self>) {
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
            dirty: false,
            content: TabContent::Settings,
        });
        self.active_tab = self.tabs.len() - 1;
        self.sync_preview_visibility(cx);
        cx.notify();
    }

    fn open_git_commit(&mut self, cx: &mut Context<Self>) {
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
            title: "Git 提交".into(),
            path: None,
            dirty: false,
            content: TabContent::GitCommit,
        });
        self.active_tab = self.tabs.len() - 1;
        self.sync_preview_visibility(cx);
        self.refresh_git(cx);
        cx.notify();
    }

    fn refresh_git(&mut self, cx: &mut Context<Self>) {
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
                self.git.changes = snapshot.changes;
                self.git.branch = snapshot.head_branch.unwrap_or_else(|| "HEAD".into());
                self.git.branches = openstark_git::branches(&root).unwrap_or_default();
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
            }
            Err(_) => {
                self.git.changes.clear();
                self.git.branch = "未检测到 Git 仓库".into();
                self.git.loaded = true;
            }
        }
        let _ = cx;
    }

    fn refresh_selected_diff(&mut self, root: &Path) {
        let Some(file) = self.git.selected_file.clone() else {
            self.git.diff = None;
            return;
        };
        self.git.diff = openstark_git::file_diff(root, &file).ok();
    }

    fn select_git_file(&mut self, file: String, cx: &mut Context<Self>) {
        self.git.selected_file = Some(file);
        if let Some(root) = self.git.root.clone() {
            self.refresh_selected_diff(&root);
        }
        cx.notify();
    }

    fn git_commit_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        let message = self.git_message.read(cx).value().to_string();
        if message.trim().is_empty() {
            self.git.feedback = Some("请填写提交信息".into());
            cx.notify();
            return;
        }
        // 有勾选时仅提交勾选文件；未勾选任何文件时提交全部变更
        let selected: Vec<String> = self.git.checked.iter().cloned().collect();
        let result = (|| -> Result<(), openstark_git::GitError> {
            if selected.is_empty() {
                openstark_git::stage_all(&root)?;
            } else {
                openstark_git::stage_selection(&root, &selected)?;
            }
            openstark_git::commit(&root, message.trim())?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.git.feedback = Some(if selected.is_empty() {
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
                self.refresh_git(cx);
            }
            Err(err) => {
                self.git.feedback = Some(format!("提交失败：{err}"));
            }
        }
        cx.notify();
    }

    /// Git 侧栏：执行简单 git 子命令（pull/push/fetch 等回退命令行）。
    fn git_cli_action(&mut self, args: &[&str], cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        match openstark_git::git_cli(&root, args) {
            Ok(output) => {
                let summary = output.lines().next().unwrap_or("完成").to_owned();
                self.git.feedback = Some(format!("git {} 完成：{summary}", args.join(" ")));
            }
            Err(err) => self.git.feedback = Some(format!("git {} 失败：{err}", args.join(" "))),
        }
        self.refresh_git(cx);
        cx.notify();
    }

    /// 合并选定分支进当前分支。
    fn git_merge_branch_action(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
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
            Err(err) => self.git.feedback = Some(format!("合并失败：{err}")),
        }
        self.git.branch_popover = false;
        self.refresh_git(cx);
        cx.notify();
    }

    // ---- 搜索 ----

    fn run_search(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.workspace.root().map(Path::to_path_buf) else {
            self.show_toast("请先打开文件夹");
            cx.notify();
            return;
        };
        let query = self.search_query.read(cx).value().to_string();
        if query.trim().is_empty() {
            self.search.hits.clear();
            cx.notify();
            return;
        }
        let options = SearchOptions {
            case_sensitive: self.search.case_sensitive,
            regex: self.search.regex,
            whole_word: self.search.whole_word,
            include: Vec::new(),
            exclude: Vec::new(),
            directories: Vec::new(),
        };
        let flag = CancelFlag::new();
        self.search.cancel = Some(flag.clone());
        self.search.searching = true;
        self.search.query = query.clone().into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    openstark_search::search_cancellable(&root, &query, &options, &flag)
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                shell.search.searching = false;
                match result {
                    Ok(hits) => shell.search.hits = hits,
                    Err(err) => shell.search.feedback = Some(format!("搜索失败：{err}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn run_replace_all(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.workspace.root().map(Path::to_path_buf) else {
            self.show_toast("请先打开文件夹");
            cx.notify();
            return;
        };
        let query = self.search_query.read(cx).value().to_string();
        let replacement = self.search_replace.read(cx).value().to_string();
        if query.trim().is_empty() {
            return;
        }
        let options = SearchOptions {
            case_sensitive: self.search.case_sensitive,
            regex: self.search.regex,
            whole_word: self.search.whole_word,
            include: Vec::new(),
            exclude: Vec::new(),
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

    fn jump_to_location(
        &mut self,
        path: PathBuf,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    /// 当前活动编辑器标签的（状态、语言、路径、光标字节偏移）。
    fn active_editor(
        &self,
        cx: &Context<Self>,
    ) -> Option<(Entity<EditorState>, LanguageKind, PathBuf, usize)> {
        let tab = self.tabs.get(self.active_tab)?;
        let TabContent::Editor { state, language } = &tab.content else {
            return None;
        };
        let path = tab.path.clone()?;
        let offset = state.read(cx).cursor();
        Some((state.clone(), *language, path, offset))
    }

    /// 查找引用：请求 LSP `textDocument/references` 并以弹出列表展示。
    fn lsp_find_references(&mut self, cx: &mut Context<Self>) {
        let Some((state, language, path, offset)) = self.active_editor(cx) else {
            self.show_toast("当前标签不是可编辑代码文件");
            cx.notify();
            return;
        };
        let Some((client, ready, uri)) =
            lsp_bridge::session_for_language(&self.lsp, language, &path)
        else {
            self.show_toast("未检测到该语言的语言服务器");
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
    fn lsp_format_document(&mut self, cx: &mut Context<Self>) {
        let Some((state, language, path, _offset)) = self.active_editor(cx) else {
            self.show_toast("当前标签不是可编辑代码文件");
            cx.notify();
            return;
        };
        let Some((client, ready, uri)) =
            lsp_bridge::session_for_language(&self.lsp, language, &path)
        else {
            self.show_toast("未检测到该语言的语言服务器");
            cx.notify();
            return;
        };
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "options": {
                "tabSize": self.settings.editor.tab_size.max(1),
                "insertSpaces": true,
            },
        });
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
    fn lsp_start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((state, language, path, offset)) = self.active_editor(cx) else {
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
        self.open_prompt(
            "重命名符号（输入新名称）",
            "新名称",
            "",
            PromptAction::LspRename,
            window,
            cx,
        );
    }

    fn perform_rename(&mut self, new_name: String, cx: &mut Context<Self>) {
        let Some((path, position)) = self.rename_target.take() else {
            return;
        };
        let Some((state, language, _, _)) = self.active_editor(cx) else {
            return;
        };
        let Some((client, ready, uri)) =
            lsp_bridge::session_for_language(&self.lsp, language, &path)
        else {
            self.show_toast("未检测到该语言的语言服务器");
            return;
        };
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "position": position,
            "newName": new_name,
        });
        cx.spawn(async move |this, cx| {
            let result =
                lsp_bridge::request_async(client, ready, "textDocument/rename", params).await;
            let _ = this.update(cx, |shell, _cx| match result {
                Ok(value) => match serde_json::from_value::<lsp_types::WorkspaceEdit>(value) {
                    Ok(edit) => {
                        let current_uri = openstark_lsp::path_to_uri(&path);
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

impl AppShell {
    // ---- 动作处理 ----

    fn handle_save(&mut self, cx: &mut Context<Self>) {
        self.save_active(cx);
    }

    fn handle_close_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab(self.active_tab, window, cx);
    }

    fn handle_next_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        let next = (self.active_tab + 1) % self.tabs.len();
        self.switch_tab(next, window, cx);
    }

    fn handle_prev_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn handle_toggle_panel(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        if self.panel == panel && self.side_open {
            self.side_open = false;
        } else {
            self.panel = panel;
            self.side_open = true;
        }
        if panel == Panel::Git {
            self.refresh_git(cx);
        }
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key != "escape" {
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
        if self.menu_open {
            self.menu_open = false;
            cx.notify();
            return;
        }
        if self.focus_mode {
            self.focus_mode = false;
            cx.notify();
        }
    }

    fn apply_editor_settings_to_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        for tab in &self.tabs {
            if let TabContent::Editor { state, .. } = &tab.content {
                state.update(cx, |state, cx| {
                    state.set_tab_size(
                        TabSize {
                            tab_size: settings.editor.tab_size.max(1),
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

// ---- 渲染 ----

const ACTIVITY_WIDTH: f32 = 60.;
const SIDEBAR_WIDTH: f32 = 248.;
const TABBAR_HEIGHT: f32 = 44.;
const STATUS_HEIGHT: f32 = 30.;

fn window_button(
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

fn tool_button(
    id: impl Into<gpui::ElementId>,
    icon: IconName,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let _ = p;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|style| style.bg(p.surface2))
        .on_click(on_click)
        .child(Icon::new(icon).with_size(px(15.)))
}

impl AppShell {
    fn render_activity(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let logo = div()
            .id("focus-enter")
            .flex()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(px(8.))
            .bg(p.tint)
            .text_color(p.accent_text)
            .text_size(px(15.))
            .font_weight(FontWeight::BOLD)
            .cursor_pointer()
            .hover(move |style| style.opacity(0.85))
            .on_click(cx.listener(|this, _, window, cx| {
                this.focus_mode = true;
                this.focus_handle.focus(window, cx);
                cx.notify();
            }))
            .child("V");

        let mut column = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .w(px(ACTIVITY_WIDTH))
            .h_full()
            .py(px(12.))
            .bg(p.side_bg)
            .border_r_1()
            .border_color(p.border)
            .flex_shrink_0()
            .child(logo)
            .child(div().w(px(16.)).h(px(1.)).bg(p.border).my(px(2.)));

        for (index, panel) in Panel::ALL.into_iter().enumerate() {
            let active = self.panel == panel && self.side_open;
            column = column.child(
                div()
                    .id(("act", index))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(28.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(if active { p.accent_text } else { p.fg2 })
                    .when(active, |this| this.bg(p.tint))
                    .hover(move |style| style.bg(p.surface2).text_color(p.fg))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.handle_toggle_panel(panel, window, cx)
                    }))
                    .child(Icon::new(panel.icon()).with_size(px(22.))),
            );
        }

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
                .size(px(28.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(if terminal_active {
                    p.accent_text
                } else {
                    p.fg2
                })
                .when(terminal_active, |this| this.bg(p.tint))
                .hover(move |style| style.bg(p.surface2).text_color(p.fg))
                .on_click(cx.listener(|this, _, window, cx| this.open_terminal(window, cx)))
                .child(Icon::new(IconName::SquareTerminal).with_size(px(22.))),
        );

        column = column.child(div().flex_1());

        // 命令面板
        column = column.child(
            div()
                .id("act-command")
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(p.fg2)
                .hover(move |style| style.bg(p.surface2).text_color(p.fg))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_overlay(OverlayMode::Command, window, cx)
                }))
                .child(Icon::new(IconName::Command).with_size(px(22.))),
        );
        // 菜单与设置
        column = column.child(
            div()
                .id("act-settings")
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(if self.menu_open { p.accent_text } else { p.fg2 })
                .when(self.menu_open, |this| this.bg(p.tint))
                .hover(move |style| style.bg(p.surface2).text_color(p.fg))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.menu_open = !this.menu_open;
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                }))
                .child(Icon::new(IconName::Settings).with_size(px(22.))),
        );

        column
    }

    fn render_menu_popover(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let items: Vec<(&'static str, CommandAction)> = vec![
            ("打开文件夹…", CommandAction::OpenFolder),
            ("保存", CommandAction::Save),
            ("在文件中查找…", CommandAction::SearchPanel),
            ("专注模式", CommandAction::ToggleFocusMode),
            ("切换主题", CommandAction::ToggleTheme),
            ("新建终端", CommandAction::NewTerminal),
            ("Git 提交窗口", CommandAction::GitCommit),
            ("设置", CommandAction::OpenSettings),
            ("关于 OpenStark", CommandAction::About),
        ];
        let mut panel = div()
            .id("main-menu")
            .absolute()
            .left(px(64.))
            .bottom(px(40.))
            .w(px(220.))
            .p(px(6.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .gap(px(2.));
        for (label, action) in items {
            panel = panel.child(
                div()
                    .id(SharedString::from(format!("menu-{label}")))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .text_color(p.fg)
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.surface2))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.menu_open = false;
                        this.run_command(action, cx);
                    }))
                    .child(label),
            );
        }
        panel.occlude()
    }

    fn render_sidebar(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let header = h_flex()
            .h(px(48.))
            .px(px(16.))
            .justify_between()
            .text_color(p.fg)
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.panel.title());

        let body = match self.panel {
            Panel::Files => self.render_files_panel(p, cx).into_any_element(),
            Panel::Search => self.render_search_panel(p, cx).into_any_element(),
            Panel::Git => self.render_git_panel(p, cx).into_any_element(),
            Panel::Knowledge => div()
                .p(px(16.))
                .gap(px(6.))
                .flex()
                .flex_col()
                .text_color(p.fg_muted)
                .child(div().text_color(p.fg).child("知识库"))
                .child("阶段 2 提供知识库笔记浏览、双链、标签与反向链接。")
                .into_any_element(),
            Panel::Remote => div()
                .p(px(16.))
                .gap(px(6.))
                .flex()
                .flex_col()
                .text_color(p.fg_muted)
                .child(div().text_color(p.fg).child("远程资源管理器"))
                .child("阶段 2 提供 WSL / SSH 连接管理与远端工作区。")
                .into_any_element(),
        };

        div()
            .flex()
            .flex_col()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_shrink_0()
            .bg(p.side_bg)
            .border_r_1()
            .border_color(p.border)
            .child(header)
            .child(body)
    }

    fn render_files_panel(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let root_name = self.workspace.name();
        let version = self.workspace.version();
        let rows = self.workspace.tree_rows();

        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_hidden();

        // 工作区根行 + 操作按钮
        let mut root_row = h_flex()
            .px(px(12.))
            .py(px(6.))
            .gap(px(6.))
            .items_center()
            .text_color(p.fg)
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().flex_1().child(root_name));
        root_row = root_row
            .child(tool_button(
                "files-new-file",
                IconName::FilePlus,
                p,
                cx.listener(|this, _, window, cx| this.prompt_new_file(window, cx)),
            ))
            .child(tool_button(
                "files-new-folder",
                IconName::FolderPlus,
                p,
                cx.listener(|this, _, window, cx| this.prompt_new_folder(window, cx)),
            ))
            .child(tool_button(
                "files-refresh",
                IconName::RefreshCw,
                p,
                cx.listener(|this, _, _, cx| {
                    this.workspace.refresh_file_index();
                    this.refresh_git(cx);
                    cx.notify();
                }),
            ));
        body = body.child(root_row);

        let mut list = div()
            .id(("file-tree", version))
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        if rows.is_empty() {
            list = list.child(
                div()
                    .px(px(16.))
                    .py(px(8.))
                    .text_color(p.fg_muted)
                    .text_size(px(13.))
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
            let path_click = path.clone();
            let status_letter = if is_dir {
                None
            } else {
                git_statuses
                    .iter()
                    .find(|(file, _)| *file == relative)
                    .map(|(_, letter)| *letter)
            };
            let name_color = status_letter.map(|letter| git_status_color(letter, p));
            let mut row_el = h_flex()
                .id(("tree-row", index))
                .pl(px(12. + depth as f32 * 14.))
                .pr(px(8.))
                .py(px(4.))
                .gap(px(6.))
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(13.))
                .text_color(p.fg2)
                .hover(move |style| style.bg(p.surface2))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        if event.click_count >= 2 {
                            if is_dir {
                                this.workspace.toggle_dir(&path_click);
                                cx.notify();
                            } else {
                                this.open_file(path_click.clone(), window, cx);
                            }
                        }
                    }),
                );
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
                    .child(file_type_icon(&row.name, p));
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
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(git_status_color(letter, p))
                        .child(letter.to_string()),
                );
            }
            let preview_kind = row
                .path
                .to_str()
                .and_then(|_| openstark_preview::markdown::preview_kind(&row.path));
            let preview_path = row.path.clone();
            let preview_can = preview_kind.is_some() && !row.is_dir;
            row_el = row_el
                .when(preview_can, |this| {
                    this.child(tool_button(
                        SharedString::from(format!("preview-{index}")),
                        IconName::Eye,
                        p,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            if let Some(kind) = preview_kind {
                                this.open_preview_for_path(preview_path.clone(), kind, window, cx);
                            }
                        }),
                    ))
                })
                .child(tool_button(
                    SharedString::from(format!("rename-{index}")),
                    IconName::Pencil,
                    p,
                    cx.listener({
                        let path = path.clone();
                        let relative = relative.clone();
                        move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.prompt_rename(path.clone(), relative.clone(), window, cx);
                        }
                    }),
                ))
                .child(tool_button(
                    SharedString::from(format!("delete-{index}")),
                    IconName::Trash,
                    p,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.prompt_delete(path.clone(), window, cx);
                    }),
                ));
            list = list.child(row_el);
        }
        body.child(list)
    }

    fn render_search_panel(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p(px(12.))
            .gap(px(8.));

        panel = panel
            .child(Input::new(&self.search_query).small())
            .child(Input::new(&self.search_replace).small());

        // 选项行
        let options = h_flex().gap(px(4.)).items_center().text_size(px(11.));
        let options = options
            .child(
                div()
                    .id("search-case")
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .bg(if self.search.case_sensitive {
                        p.tint
                    } else {
                        p.surface2
                    })
                    .text_color(if self.search.case_sensitive {
                        p.accent_text
                    } else {
                        p.fg2
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.search.case_sensitive = !this.search.case_sensitive;
                        cx.notify();
                    }))
                    .child("Aa"),
            )
            .child(
                div()
                    .id("search-regex")
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .bg(if self.search.regex {
                        p.tint
                    } else {
                        p.surface2
                    })
                    .text_color(if self.search.regex {
                        p.accent_text
                    } else {
                        p.fg2
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.search.regex = !this.search.regex;
                        cx.notify();
                    }))
                    .child(".*"),
            )
            .child(
                div()
                    .id("search-word")
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .bg(if self.search.whole_word {
                        p.tint
                    } else {
                        p.surface2
                    })
                    .text_color(if self.search.whole_word {
                        p.accent_text
                    } else {
                        p.fg2
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.search.whole_word = !this.search.whole_word;
                        cx.notify();
                    }))
                    .child("ab"),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("search-run")
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .bg(p.accent)
                    .text_color(gpui::white())
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.run_search(cx)))
                    .child(if self.search.searching {
                        "搜索中…"
                    } else {
                        "搜索"
                    }),
            )
            .child(
                div()
                    .id("search-replace-all")
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .bg(p.surface2)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.run_replace_all(cx)))
                    .child("全部替换"),
            );
        panel = panel.child(options);

        if let Some(feedback) = &self.search.feedback {
            panel = panel.child(
                div()
                    .text_size(px(11.))
                    .text_color(p.fg_muted)
                    .child(feedback.clone()),
            );
        }

        let result_count = self.search.hits.len();
        panel = panel.child(
            div()
                .text_size(px(12.))
                .text_color(p.fg_muted)
                .child(format!("{result_count} 个结果")),
        );

        let mut results = div()
            .id("search-results")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(2.));
        for (index, hit) in self.search.hits.iter().enumerate() {
            let path = hit.path.clone();
            let line = hit.line_number;
            let relative = self
                .workspace
                .root()
                .map(|root| crate::workspace::relative_path(root, &hit.path))
                .unwrap_or_else(|| hit.path.display().to_string());
            results = results.child(
                div()
                    .id(("search-hit", index))
                    .flex()
                    .flex_col()
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.surface2))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.jump_to_location(path.clone(), line as usize - 1, window, cx);
                    }))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.fg_muted)
                            .child(format!("{relative}:{line}")),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.fg2)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(hit.line.trim().to_owned()),
                    ),
            );
        }
        panel.child(results)
    }

    fn render_git_panel(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(root) = self.git.root.clone() else {
            return div()
                .p(px(16.))
                .text_color(p.fg_muted)
                .child("请先打开文件夹")
                .into_any_element();
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p(px(12.))
            .gap(px(8.));

        // 分支选择器
        let branch_label = if self.git.branch.is_empty() {
            "HEAD".to_owned()
        } else {
            self.git.branch.clone()
        };
        panel = panel.child(
            div()
                .id("git-branch-button")
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(p.surface2)
                .cursor_pointer()
                .text_color(p.fg)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.git.branch_popover = !this.git.branch_popover;
                    cx.notify();
                }))
                .child(Icon::new(IconName::GitBranch).with_size(px(14.)))
                .child(div().flex_1().child(branch_label))
                .child(Icon::new(IconName::ChevronDown).with_size(px(12.))),
        );

        if self.git.branch_popover {
            let filter = self.git_branch_filter.read(cx).value().to_lowercase();
            let branches: Vec<_> = self
                .git
                .branches
                .iter()
                .filter(|branch| branch.name.to_lowercase().contains(&filter))
                .cloned()
                .collect();
            let mut pop = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .p(px(6.))
                .rounded(px(10.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border);
            pop = pop
                .child(Input::new(&self.git_branch_filter).small())
                .child(
                    div()
                        .id("git-new-branch")
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .hover(move |style| style.bg(p.surface2))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.prompt_new_branch(window, cx);
                        }))
                        .child("＋ 新建分支"),
                )
                .child(
                    h_flex()
                        .gap(px(4.))
                        .child(
                            div()
                                .id("git-pull")
                                .flex_1()
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .hover(move |style| style.bg(p.surface2))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.git_cli_action(&["pull"], cx);
                                }))
                                .child("拉取"),
                        )
                        .child(
                            div()
                                .id("git-push")
                                .flex_1()
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .hover(move |style| style.bg(p.surface2))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.git_cli_action(&["push"], cx);
                                }))
                                .child("推送"),
                        )
                        .child(
                            div()
                                .id("git-fetch")
                                .flex_1()
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .hover(move |style| style.bg(p.surface2))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.git_cli_action(&["fetch"], cx);
                                }))
                                .child("获取"),
                        ),
                )
                .child(
                    div()
                        .id("git-open-commit")
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .hover(move |style| style.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.git.branch_popover = false;
                            this.open_git_commit(cx);
                        }))
                        .child("提交 / 日志窗口…"),
                )
                .child(
                    div()
                        .id("git-stash-save")
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .hover(move |style| style.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.stash_save_action(cx);
                        }))
                        .child("Stash 当前变更"),
                );
            for (index, branch) in branches.iter().enumerate() {
                let name = branch.name.clone();
                let is_head = branch.is_head;
                let remote = branch.remote;
                pop = pop.child(
                    div()
                        .id(("git-branch-item", index))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(if is_head { p.accent_text } else { p.fg2 })
                        .hover(move |style| style.bg(p.surface2))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.checkout_branch_action(name.clone(), cx);
                        }))
                        .child(if is_head { "✓ " } else { "" })
                        .child(div().flex_1().child(format!(
                            "{}{}",
                            branch.name,
                            if remote { " (远程)" } else { "" }
                        )))
                        .when(!is_head, |this| {
                            let merge_name = branch.name.clone();
                            this.child(tool_button(
                                SharedString::from(format!("git-merge-{index}")),
                                IconName::GitMerge,
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.git_merge_branch_action(merge_name.clone(), cx);
                                }),
                            ))
                        }),
                );
            }
            panel = panel.child(pop);
        }

        // 变更列表
        let changes = self.git.changes.clone();
        let checked_count = self.git.checked.len();
        panel = panel.child(
            h_flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(p.fg_muted)
                        .child(format!(
                            "本地更改（{}）{}",
                            changes.len(),
                            if checked_count > 0 {
                                format!(" · 已勾选 {checked_count}")
                            } else {
                                String::new()
                            }
                        )),
                )
                .child(
                    div()
                        .id("git-check-all")
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(p.surface2)
                        .text_size(px(11.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.git.checked.len() == this.git.changes.len() {
                                this.git.checked.clear();
                            } else {
                                this.git.checked = this
                                    .git
                                    .changes
                                    .iter()
                                    .map(|change| {
                                        change.path.to_string_lossy().replace(['\\', '/'], "/")
                                    })
                                    .collect();
                            }
                            cx.notify();
                        }))
                        .child(if checked_count == changes.len() && !changes.is_empty() {
                            "取消全选"
                        } else {
                            "全选"
                        }),
                ),
        );
        let mut list = div()
            .id("git-changes")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(1.));
        for (index, change) in changes.iter().enumerate() {
            let file = change.path.to_string_lossy().replace('\\', "/");
            let letter = change.letter();
            let is_selected = self.git.selected_file.as_deref() == Some(file.as_str());
            let color = match letter {
                'A' => p.success,
                'M' => p.accent_text,
                'D' => p.danger,
                'C' => p.danger,
                _ => p.warn,
            };
            let is_checked = self.git.checked.contains(&file);
            let file_for_click = file.clone();
            let file_for_stage = file.clone();
            let file_for_rollback = file.clone();
            let file_for_check = file.clone();
            list = list.child(
                div()
                    .id(("git-change", index))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(is_selected, |this| this.bg(p.surface2))
                    .hover(move |style| style.bg(p.surface2))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_git_file(file_for_click.clone(), cx);
                    }))
                    .child(
                        div()
                            .id(("git-check", index))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(14.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(if is_checked { p.accent } else { p.border })
                            .when(is_checked, |this| this.bg(p.accent))
                            .cursor_pointer()
                            .text_size(px(10.))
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
                    .child(
                        div()
                            .w(px(10.))
                            .text_color(color)
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(letter.to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.))
                            .child(file.clone()),
                    )
                    .child(tool_button(
                        SharedString::from(format!("git-stage-{index}")),
                        if change.staged() {
                            IconName::Minus
                        } else {
                            IconName::Plus
                        },
                        p,
                        cx.listener(move |this, _, _, cx| {
                            this.git_toggle_stage(file_for_stage.clone(), cx);
                        }),
                    ))
                    .child(tool_button(
                        SharedString::from(format!("git-rollback-{index}")),
                        IconName::RotateCcw,
                        p,
                        cx.listener(move |this, _, window, cx| {
                            let _ = &this;
                            let file = file_for_rollback.clone();
                            let rx = window.prompt(
                                gpui::PromptLevel::Warning,
                                "回滚文件变更？",
                                Some(&format!("将丢弃 {file} 的工作区修改（未跟踪文件会被删除）")),
                                &[
                                    gpui::PromptButton::ok("回滚"),
                                    gpui::PromptButton::cancel("取消"),
                                ],
                                cx,
                            );
                            cx.spawn(async move |this, cx| {
                                if let Ok(0) = rx.await {
                                    let _ = this.update(cx, |shell, cx| {
                                        shell.git_rollback_file(file, cx);
                                    });
                                }
                            })
                            .detach();
                        }),
                    )),
            );
        }
        panel = panel.child(list);

        // 提交信息 + 提交按钮
        panel =
            panel
                .child(
                    div()
                        .h(px(96.))
                        .w_full()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(p.border)
                        .overflow_hidden()
                        .child(Textarea::new(&self.git_message).size_full()),
                )
                .child(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .child(
                            div()
                                .id("git-commit-button")
                                .px(px(12.))
                                .py(px(6.))
                                .rounded(px(8.))
                                .bg(p.accent)
                                .text_color(gpui::white())
                                .text_size(px(12.))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.git_commit_action(window, cx)
                                }))
                                .child("提交"),
                        )
                        .child(
                            div()
                                .id("git-open-window-button")
                                .px(px(10.))
                                .py(px(6.))
                                .rounded(px(8.))
                                .bg(p.surface2)
                                .text_size(px(12.))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.open_git_commit(cx)))
                                .child("提交窗口"),
                        ),
                );
        if let Some(feedback) = &self.git.feedback {
            panel = panel.child(
                div()
                    .text_size(px(11.))
                    .text_color(p.fg_muted)
                    .child(feedback.clone()),
            );
        }
        let _ = root;
        panel.into_any_element()
    }

    fn render_tabbar(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut strip = h_flex()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(8.))
            .bg(p.surface2);

        for index in 0..self.tabs.len() {
            let active = self.active_tab == index;
            let title = if self.tabs[index].dirty {
                format!("● {}", self.tabs[index].title)
            } else {
                self.tabs[index].title.clone()
            };
            let can_close = self.tabs.len() > 1;
            strip = strip.child(
                div()
                    .id(("tab", index))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(if active { p.fg } else { p.fg2 })
                    .when(active, |this| this.bg(p.surface3))
                    .hover(move |style| style.text_color(p.fg))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.switch_tab(index, window, cx);
                    }))
                    .child(
                        div()
                            .max_w(px(150.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.))
                            .child(title),
                    )
                    .when(can_close, |this| {
                        this.child(
                            div()
                                .id(("tab-close", index))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(16.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .hover(move |style| style.bg(p.surface2))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.close_tab(index, window, cx);
                                }))
                                .child(Icon::new(IconName::X).with_size(px(11.))),
                        )
                    }),
            );
        }

        let left = if self.focus_mode {
            Some(
                div()
                    .id("focus-exit")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(34.))
                    .rounded(px(8.))
                    .bg(p.tint)
                    .text_color(p.accent_text)
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .hover(move |style| style.opacity(0.85))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.focus_mode = false;
                        this.focus_handle.focus(window, cx);
                        cx.notify();
                    }))
                    .child("V"),
            )
        } else {
            None
        };

        h_flex()
            .h(px(TABBAR_HEIGHT))
            .flex_shrink_0()
            .gap(px(8.))
            .px(px(20.))
            .bg(p.side_bg)
            .border_b_1()
            .border_color(p.border)
            .when_some(left, |this, left| this.child(left))
            .when(!self.focus_mode, |this| {
                this.child(
                    div()
                        .flex_1()
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
            })
            .when(self.focus_mode, |this| this.child(div().flex_1()))
            .child(div().max_w(px(680.)).overflow_hidden().child(strip))
            .child(
                div()
                    .id("tab-new")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(p.fg2)
                    .hover(move |style| style.bg(p.surface2))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.workspace.root().is_some() {
                            this.prompt_new_file(window, cx);
                        } else {
                            this.prompt_open_folder(cx);
                        }
                    }))
                    .child(Icon::new(IconName::Plus).with_size(px(14.))),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(window_button(
                        "win-min",
                        WindowControlArea::Min,
                        IconName::Minus,
                        p.surface2,
                        p.fg2,
                        p.surface3,
                    ))
                    .child(window_button(
                        "win-max",
                        WindowControlArea::Max,
                        IconName::Square,
                        p.surface2,
                        p.fg2,
                        p.surface3,
                    ))
                    .child(window_button(
                        "win-close",
                        WindowControlArea::Close,
                        IconName::X,
                        p.danger,
                        p.bg,
                        p.danger,
                    )),
            )
    }

    fn render_breadcrumb_for(&self, path: &Path, title: &str, p: Palette) -> impl IntoElement {
        let mut crumbs: Vec<String> = Vec::new();
        if let Some(root) = self.workspace.root() {
            let relative = crate::workspace::relative_path(root, path);
            crumbs = relative.split('/').map(ToOwned::to_owned).collect();
        } else {
            crumbs.push(title.to_owned());
        }
        let mut bar = h_flex()
            .gap(px(6.))
            .px(px(20.))
            .py(px(6.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.border)
            .text_color(p.fg_muted)
            .text_size(px(12.));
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

    fn render_settings(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.settings.clone();
        let mut page = div()
            .id("settings-page")
            .flex()
            .flex_col()
            .size_full()
            .overflow_y_scroll()
            .p(px(28.))
            .gap(px(16.))
            .bg(p.bg)
            .text_color(p.fg);

        page = page.child(
            div()
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("设置"),
        );

        // 外观卡片
        let mut appearance = section_card("外观", p);
        appearance = appearance.child(
            h_flex()
                .justify_between()
                .items_center()
                .py(px(6.))
                .child("主题")
                .child(
                    h_flex()
                        .gap(px(6.))
                        .children(ThemePreference::ALL.into_iter().map(|pref| {
                            let active = settings.appearance.theme == pref;
                            div()
                                .id(SharedString::from(format!("theme-{pref:?}")))
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .text_size(px(12.))
                                .cursor_pointer()
                                .bg(if active { p.tint } else { p.surface2 })
                                .text_color(if active { p.accent_text } else { p.fg2 })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_theme_preference(pref, cx);
                                }))
                                .child(pref.label())
                        })),
                ),
        );
        page = page.child(appearance);

        // 编辑器卡片
        let mut editor = section_card("编辑器", p);
        editor = editor
            .child(setting_row(
                "字号（px）",
                format!("{}", settings.editor.font_size),
                p,
            ))
            .child(setting_row(
                "缩进宽度",
                format!("{}", settings.editor.tab_size),
                p,
            ))
            .child(setting_row(
                "自动换行",
                if settings.editor.word_wrap {
                    "开启"
                } else {
                    "关闭"
                }
                .to_owned(),
                p,
            ))
            .child(setting_row(
                "括号自动闭合",
                if settings.editor.auto_close_brackets {
                    "开启"
                } else {
                    "关闭"
                }
                .to_owned(),
                p,
            ))
            .child(setting_row(
                "智能缩进",
                if settings.editor.smart_indent {
                    "开启"
                } else {
                    "关闭"
                }
                .to_owned(),
                p,
            ));
        // 可点击调节的快捷按钮
        editor = editor.child(
            h_flex()
                .gap(px(6.))
                .pt(px(8.))
                .child(settings_action_button(
                    "font-dec",
                    "字号 −",
                    p,
                    cx.listener(|this, _, _, cx| {
                        this.settings.editor.font_size =
                            (this.settings.editor.font_size - 1.0).clamp(9.0, 28.0);
                        apply_editor_font(&this.settings, cx);
                        this.persist_settings();
                        cx.notify();
                    }),
                ))
                .child(settings_action_button(
                    "font-inc",
                    "字号 ＋",
                    p,
                    cx.listener(|this, _, _, cx| {
                        this.settings.editor.font_size =
                            (this.settings.editor.font_size + 1.0).clamp(9.0, 28.0);
                        apply_editor_font(&this.settings, cx);
                        this.persist_settings();
                        cx.notify();
                    }),
                ))
                .child(settings_action_button(
                    "tab-dec",
                    "缩进 −",
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.settings.editor.tab_size =
                            this.settings.editor.tab_size.saturating_sub(1).max(1);
                        this.apply_editor_settings_to_active(window, cx);
                        this.persist_settings();
                        cx.notify();
                    }),
                ))
                .child(settings_action_button(
                    "tab-inc",
                    "缩进 ＋",
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.settings.editor.tab_size = (this.settings.editor.tab_size + 1).min(8);
                        this.apply_editor_settings_to_active(window, cx);
                        this.persist_settings();
                        cx.notify();
                    }),
                ))
                .child(settings_action_button(
                    "toggle-wrap",
                    "切换自动换行",
                    p,
                    cx.listener(|this, _, _, cx| {
                        this.settings.editor.word_wrap = !this.settings.editor.word_wrap;
                        this.persist_settings();
                        cx.notify();
                    }),
                ))
                .child(settings_action_button(
                    "toggle-auto-close",
                    "切换括号闭合",
                    p,
                    cx.listener(|this, _, window, cx| {
                        this.settings.editor.auto_close_brackets =
                            !this.settings.editor.auto_close_brackets;
                        this.apply_editor_settings_to_active(window, cx);
                        this.persist_settings();
                        cx.notify();
                    }),
                )),
        );
        page = page.child(editor);

        // 语言服务器卡片
        let mut lsp_card = section_card("语言服务器（从本机环境探测，可留空自动探测）", p);
        for (kind, running) in self.lsp.statuses() {
            let failure = self
                .lsp
                .failure(kind)
                .map(ToOwned::to_owned)
                .unwrap_or_default();
            let path = self.settings.lsp.get(kind).unwrap_or("").to_owned();
            lsp_card = lsp_card.child(
                div()
                    .flex()
                    .flex_col()
                    .py(px(6.))
                    .gap(px(2.))
                    .child(
                        h_flex().justify_between().child(kind.display_name()).child(
                            div()
                                .text_size(px(11.))
                                .text_color(if running { p.success } else { p.fg_muted })
                                .child(if running {
                                    "运行中"
                                } else if failure.is_empty() {
                                    "未启动"
                                } else {
                                    "未检测到"
                                }),
                        ),
                    )
                    .child(div().text_size(px(11.)).text_color(p.fg_muted).child(
                        if path.is_empty() {
                            format!("自动探测：{}", kind.executable())
                        } else {
                            path
                        },
                    )),
            );
        }
        page = page.child(lsp_card);

        // 终端卡片
        let mut terminal_card = section_card("终端", p);
        terminal_card = terminal_card.child(setting_row(
            "Shell",
            if settings.terminal.shell.is_empty() {
                "自动（Windows 默认 powershell.exe）".into()
            } else {
                settings.terminal.shell.clone()
            },
            p,
        ));
        page = page.child(terminal_card);

        // 快捷键卡片：点击后输入新的按键串
        let mut shortcut_card = section_card("快捷键（点击修改，格式如 ctrl-shift-p）", p);
        for action in crate::settings::ShortcutAction::ALL {
            let value = settings.shortcuts.get(action).to_owned();
            shortcut_card = shortcut_card.child(
                div()
                    .id(SharedString::from(format!("shortcut-{}", action.label())))
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(5.))
                    .px(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .hover(move |style| style.bg(p.surface2))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let current = this.settings.shortcuts.get(action).to_owned();
                        this.prompt_state = Some(InputPrompt {
                            title: "修改快捷键",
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
                    .child(action.label())
                    .child(div().text_color(p.accent_text).child(value)),
            );
        }
        page = page.child(shortcut_card);
        page
    }

    fn render_git_commit(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.git.loaded {
            self.refresh_git(cx);
        }
        let mut page = div()
            .flex()
            .flex_col()
            .size_full()
            .bg(p.bg)
            .text_color(p.fg)
            .gap(px(10.))
            .p(px(16.));

        // 顶部工具栏
        let mut toolbar = h_flex().gap(px(8.)).items_center();
        for (index, label) in ["提交", "日志"].into_iter().enumerate() {
            let active = self.git.selected_tab == index;
            toolbar = toolbar.child(
                div()
                    .id(("git-tab", index))
                    .px(px(12.))
                    .py(px(5.))
                    .rounded(px(8.))
                    .text_size(px(12.))
                    .cursor_pointer()
                    .bg(if active { p.surface3 } else { p.surface2 })
                    .text_color(if active { p.fg } else { p.fg2 })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.selected_tab = index;
                        cx.notify();
                    }))
                    .child(label),
            );
        }
        toolbar = toolbar.child(div().flex_1()).child(
            div()
                .px(px(8.))
                .py(px(4.))
                .rounded(px(6.))
                .bg(p.surface2)
                .text_size(px(12.))
                .child(format!("分支：{}", self.git.branch)),
        );
        page = page.child(toolbar);

        if self.git.selected_tab == 1 {
            // 日志视图
            let mut log_list = div()
                .id("git-log")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .gap(px(2.));
            for commit in &self.git.log {
                let graph = if commit.parents.len() > 1 {
                    "◆"
                } else {
                    "●"
                };
                log_list = log_list.child(
                    h_flex()
                        .gap(px(10.))
                        .px(px(6.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .hover(move |style| style.bg(p.surface2))
                        .child(div().text_color(p.accent_text).child(graph))
                        .child(
                            div()
                                .w(px(64.))
                                .text_color(p.warn)
                                .text_size(px(12.))
                                .child(commit.id.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(12.))
                                .child(commit.summary.clone()),
                        )
                        .child(
                            div()
                                .text_color(p.fg_muted)
                                .text_size(px(11.))
                                .child(commit.author.clone()),
                        ),
                );
            }
            return page.child(log_list);
        }

        // 提交视图：左变更列表 / 右 Diff
        let mut left = div()
            .flex()
            .flex_col()
            .w(px(280.))
            .flex_shrink_0()
            .gap(px(8.))
            .border_r_1()
            .border_color(p.border)
            .pr(px(10.));
        let changes = self.git.changes.clone();
        let checked_all = !changes.is_empty() && self.git.checked.len() == changes.len();
        let checked_count = self.git.checked.len();
        left = left.child(
            h_flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(11.))
                .text_color(p.fg_muted)
                .child(
                    div()
                        .id("git-window-check-all")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(14.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(if checked_all { p.accent } else { p.border })
                        .when(checked_all, |this| this.bg(p.accent))
                        .cursor_pointer()
                        .text_size(px(10.))
                        .text_color(gpui::white())
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.git.checked.len() == this.git.changes.len() {
                                this.git.checked.clear();
                            } else {
                                this.git.checked = this
                                    .git
                                    .changes
                                    .iter()
                                    .map(|change| {
                                        change.path.to_string_lossy().replace(['\\', '/'], "/")
                                    })
                                    .collect();
                            }
                            cx.notify();
                        }))
                        .when(checked_all, |this| this.child("✓")),
                )
                .child(format!("已勾选 {checked_count}/{}", changes.len())),
        );
        let mut changes_list = div()
            .id("git-commit-changes")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(1.));
        for change in &changes {
            let file = change.path.to_string_lossy().replace(['\\', '/'], "/");
            let letter = change.letter();
            let selected = self.git.selected_file.as_deref() == Some(file.as_str());
            let checked = self.git.checked.contains(&file);
            let file_click = file.clone();
            let file_check = file.clone();
            changes_list = changes_list.child(
                div()
                    .id(SharedString::from(format!("commit-change-{file}")))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(selected, |this| this.bg(p.surface2))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_git_file(file_click.clone(), cx);
                    }))
                    .child(
                        div()
                            .id(SharedString::from(format!("commit-check-{file}")))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(14.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(if checked { p.accent } else { p.border })
                            .when(checked, |this| this.bg(p.accent))
                            .cursor_pointer()
                            .text_size(px(10.))
                            .text_color(gpui::white())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if !this.git.checked.remove(&file_check) {
                                    this.git.checked.insert(file_check.clone());
                                }
                                cx.notify();
                            }))
                            .when(checked, |this| this.child("✓")),
                    )
                    .child(
                        div()
                            .w(px(12.))
                            .text_color(match letter {
                                'A' => p.success,
                                'M' => p.accent_text,
                                'D' => p.danger,
                                _ => p.warn,
                            })
                            .child(letter.to_string()),
                    )
                    .child(div().text_size(px(12.)).child(file)),
            );
        }
        left = left
            .child(changes_list)
            .child(
                div()
                    .h(px(104.))
                    .w_full()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.border)
                    .overflow_hidden()
                    .child(Textarea::new(&self.git_message).size_full()),
            )
            .child(
                div()
                    .id("git-commit-window-submit")
                    .px(px(12.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .bg(if checked_count > 0 {
                        p.accent
                    } else {
                        p.surface3
                    })
                    .text_color(if checked_count > 0 {
                        gpui::white()
                    } else {
                        p.fg_muted
                    })
                    .text_size(px(12.))
                    .when(checked_count > 0, |this| this.cursor_pointer())
                    .on_click(cx.listener(|this, _, window, cx| {
                        if !this.git.checked.is_empty() {
                            this.git_commit_action(window, cx);
                        }
                    }))
                    .child(if checked_count > 0 {
                        format!("提交（{checked_count}）")
                    } else {
                        "提交（未勾选）".to_owned()
                    }),
            );
        if let Some(feedback) = &self.git.feedback {
            left = left.child(
                div()
                    .text_size(px(11.))
                    .text_color(p.fg_muted)
                    .child(feedback.clone()),
            );
        }

        // 右侧 Diff
        let mut right = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .gap(px(8.));
        if let Some(diff) = &self.git.diff {
            let mut header = h_flex().gap(px(8.)).items_center();
            header = header
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(diff.path.to_string_lossy().to_string()),
                )
                .child(
                    div()
                        .text_color(p.success)
                        .text_size(px(12.))
                        .child(format!("+{}", diff.additions)),
                )
                .child(
                    div()
                        .text_color(p.danger)
                        .text_size(px(12.))
                        .child(format!("−{}", diff.deletions)),
                )
                .child(div().flex_1())
                .child(
                    h_flex()
                        .gap(px(4.))
                        .child(
                            div()
                                .id("diff-unified")
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(6.))
                                .text_size(px(11.))
                                .cursor_pointer()
                                .bg(if self.git.side_by_side {
                                    p.surface2
                                } else {
                                    p.surface3
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.git.side_by_side = false;
                                    cx.notify();
                                }))
                                .child("统一"),
                        )
                        .child(
                            div()
                                .id("diff-side-by-side")
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(6.))
                                .text_size(px(11.))
                                .cursor_pointer()
                                .bg(if self.git.side_by_side {
                                    p.surface3
                                } else {
                                    p.surface2
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.git.side_by_side = true;
                                    cx.notify();
                                }))
                                .child("并排"),
                        ),
                );
            right = right.child(header);
            let mut diff_list = div()
                .id("git-diff")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .bg(p.surface)
                .rounded(px(8.));
            if self.git.side_by_side {
                // 并排视图：把 hunk 内的删除/新增配对成左右两列
                let mut pairs: Vec<(
                    Option<&openstark_git::DiffLine>,
                    Option<&openstark_git::DiffLine>,
                )> = Vec::new();
                let mut idx = 0;
                while idx < diff.lines.len() {
                    let line = &diff.lines[idx];
                    match line.kind {
                        DiffLineKind::Hunk => {
                            pairs.push((Some(line), Some(line)));
                            idx += 1;
                        }
                        DiffLineKind::Removed => {
                            // 收集连续删除，再与后续连续新增配对
                            let mut removed = Vec::new();
                            while idx < diff.lines.len()
                                && diff.lines[idx].kind == DiffLineKind::Removed
                            {
                                removed.push(&diff.lines[idx]);
                                idx += 1;
                            }
                            let mut added = Vec::new();
                            while idx < diff.lines.len()
                                && diff.lines[idx].kind == DiffLineKind::Added
                            {
                                added.push(&diff.lines[idx]);
                                idx += 1;
                            }
                            let max = removed.len().max(added.len());
                            for i in 0..max {
                                pairs.push((removed.get(i).copied(), added.get(i).copied()));
                            }
                        }
                        DiffLineKind::Added => {
                            pairs.push((None, Some(line)));
                            idx += 1;
                        }
                        _ => {
                            pairs.push((Some(line), Some(line)));
                            idx += 1;
                        }
                    }
                }
                for (index, (left_line, right_line)) in pairs.iter().enumerate() {
                    let mut row = h_flex()
                        .id(("diff-pair", index))
                        .gap(px(1.))
                        .text_size(px(12.))
                        .items_start();
                    for (side, line) in [(0, left_line), (1, right_line)] {
                        let (bg, prefix, content, old_no, new_no) = match line {
                            Some(line) => match line.kind {
                                DiffLineKind::Added => (
                                    Some(p.diff_add_bg),
                                    "+",
                                    line.content.clone(),
                                    String::new(),
                                    line.new_lineno.map(|n| n.to_string()).unwrap_or_default(),
                                ),
                                DiffLineKind::Removed => (
                                    Some(p.diff_del_bg),
                                    "-",
                                    line.content.clone(),
                                    line.old_lineno.map(|n| n.to_string()).unwrap_or_default(),
                                    String::new(),
                                ),
                                DiffLineKind::Hunk => (
                                    Some(p.surface2),
                                    "",
                                    line.content.clone(),
                                    String::new(),
                                    String::new(),
                                ),
                                _ => (
                                    None,
                                    " ",
                                    line.content.clone(),
                                    line.old_lineno.map(|n| n.to_string()).unwrap_or_default(),
                                    line.new_lineno.map(|n| n.to_string()).unwrap_or_default(),
                                ),
                            },
                            None => (None, "", String::new(), String::new(), String::new()),
                        };
                        let no = if side == 0 { old_no } else { new_no };
                        let _ = prefix;
                        row = row.child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .flex_1()
                                .min_w(px(0.))
                                .px(px(6.))
                                .when_some(bg, |this, bg| this.bg(bg))
                                .child(div().w(px(28.)).text_color(p.fg_muted).child(no))
                                .child(div().w(px(10.)).child(prefix))
                                .child(div().flex_1().whitespace_nowrap().child(content)),
                        );
                    }
                    diff_list = diff_list.child(row);
                }
            } else {
                for (index, line) in diff.lines.iter().enumerate() {
                    let (bg, fg, prefix) = match line.kind {
                        DiffLineKind::Added => (Some(p.diff_add_bg), p.fg, "+"),
                        DiffLineKind::Removed => (Some(p.diff_del_bg), p.fg, "-"),
                        DiffLineKind::Hunk => (Some(p.surface2), p.accent_text, ""),
                        _ => (None, p.fg2, " "),
                    };
                    let old_no = line.old_lineno.map(|n| n.to_string()).unwrap_or_default();
                    let new_no = line.new_lineno.map(|n| n.to_string()).unwrap_or_default();
                    diff_list = diff_list.child(
                        div()
                            .id(("diff-line", index))
                            .flex()
                            .gap(px(8.))
                            .px(px(8.))
                            .items_center()
                            .when_some(bg, |this, bg| this.bg(bg))
                            .text_color(fg)
                            .text_size(px(12.))
                            .child(div().w(px(28.)).text_color(p.fg_muted).child(old_no))
                            .child(div().w(px(28.)).text_color(p.fg_muted).child(new_no))
                            .child(div().w(px(10.)).child(prefix))
                            .child(
                                div()
                                    .flex_1()
                                    .whitespace_nowrap()
                                    .child(line.content.clone()),
                            ),
                    );
                }
            }
            right = right.child(diff_list);
        } else {
            right = right.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(p.fg_muted)
                    .child("选择左侧文件查看差异"),
            );
        }
        let _ = &mut left;

        page.child(
            h_flex()
                .flex_1()
                .min_h(px(0.))
                .items_stretch()
                .gap(px(10.))
                .child(left)
                .child(right),
        )
    }

    fn render_welcome(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .bg(p.bg)
            .text_color(p.fg)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(52.))
                    .rounded(px(14.))
                    .bg(p.tint)
                    .text_color(p.accent_text)
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .child("V"),
            )
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("OpenStark"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(p.fg_muted)
                    .child("打开文件夹开始编辑，或按 Ctrl+P 快速打开文件"),
            )
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("welcome-open-folder")
                            .px(px(14.))
                            .py(px(7.))
                            .rounded(px(8.))
                            .bg(p.accent)
                            .text_color(gpui::white())
                            .text_size(px(13.))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.prompt_open_folder(cx)))
                            .child("打开文件夹"),
                    )
                    .child(
                        div()
                            .id("welcome-quick-open")
                            .px(px(14.))
                            .py(px(7.))
                            .rounded(px(8.))
                            .bg(p.surface2)
                            .text_size(px(13.))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_overlay(OverlayMode::QuickOpen, window, cx)
                            }))
                            .child("快速打开"),
                    ),
            )
    }

    fn render_overlay(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div()
            .id("overlay-panel")
            .w(px(560.))
            .max_h(px(460.))
            .flex()
            .flex_col()
            .rounded(px(16.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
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
            OverlayMode::QuickOpen => {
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
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .when(selected, |this| this.bg(p.tint).text_color(p.accent_text))
                            .on_click(cx.listener({
                                let path = path.clone();
                                move |this, _, _, cx| {
                                    this.overlay = OverlayMode::None;
                                    this.pending_open = Some(path.clone());
                                    cx.notify();
                                }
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
                            .rounded(px(8.))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .when(selected, |this| this.bg(p.tint).text_color(p.accent_text))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.overlay = OverlayMode::None;
                                this.run_command(action, cx);
                            }))
                            .child(div().flex_1().child(entry.label))
                            .child(
                                div()
                                    .text_size(px(11.))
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
            .bg(gpui::rgba(0x00000080))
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
}

fn file_type_icon(name: &str, p: Palette) -> gpui::Div {
    let lower = name.to_ascii_lowercase();
    let icon = if lower.ends_with(".java") {
        IconName::FileCode
    } else if lower.ends_with(".md") {
        IconName::FileText
    } else if lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".gif")
        || lower.ends_with(".svg")
        || lower.ends_with(".webp")
    {
        IconName::FileImage
    } else if lower.ends_with(".json")
        || lower.ends_with(".xml")
        || lower.ends_with(".toml")
        || lower.ends_with(".yml")
        || lower.ends_with(".yaml")
    {
        IconName::Braces
    } else if lower.ends_with(".html")
        || lower.ends_with(".htm")
        || lower.ends_with(".css")
        || lower.ends_with(".ts")
        || lower.ends_with(".tsx")
        || lower.ends_with(".js")
    {
        IconName::Code
    } else {
        IconName::File
    };
    div()
        .flex()
        .items_center()
        .text_color(p.fg_muted)
        .child(Icon::new(icon).with_size(px(14.)))
}

fn section_card(title: &'static str, p: Palette) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(16.))
        .rounded(px(16.))
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .text_size(px(13.))
        .child(
            div()
                .pb(px(4.))
                .text_color(p.fg_muted)
                .text_size(px(12.))
                .child(title),
        )
}

fn setting_row(label: &'static str, value: String, p: Palette) -> gpui::Div {
    h_flex()
        .justify_between()
        .items_center()
        .py(px(6.))
        .child(label)
        .child(div().text_color(p.fg_muted).child(value))
}

fn settings_action_button(
    id: &'static str,
    label: &'static str,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(10.))
        .py(px(4.))
        .rounded(px(6.))
        .bg(p.surface2)
        .text_size(px(12.))
        .cursor_pointer()
        .on_click(on_click)
        .child(label)
}

impl AppShell {
    // ---- 文件树操作提示（使用平台 Input 弹窗不可行，使用轻量输入弹窗状态） ----

    fn prompt_new_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.root().is_none() {
            self.prompt_open_folder(cx);
            return;
        }
        self.open_prompt(
            "新建文件（相对工作区的路径）",
            "如 src/NewFile.java",
            "",
            PromptAction::NewFile,
            window,
            cx,
        );
    }

    fn prompt_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.root().is_none() {
            self.prompt_open_folder(cx);
            return;
        }
        self.open_prompt(
            "新建文件夹（相对工作区的路径）",
            "如 src/new-folder",
            "",
            PromptAction::NewFolder,
            window,
            cx,
        );
    }

    fn prompt_rename(
        &mut self,
        path: PathBuf,
        relative: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_prompt(
            "重命名（相对工作区的路径）",
            "新路径",
            &relative,
            PromptAction::Rename(path),
            window,
            cx,
        );
    }

    fn prompt_delete(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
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

    fn open_prompt(
        &mut self,
        title: &'static str,
        placeholder: &'static str,
        initial: &str,
        action: PromptAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prompt_state = Some(InputPrompt { title, action });
        let placeholder: SharedString = placeholder.to_owned().into();
        self.prompt_input.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
            state.set_value(initial.to_owned(), window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    fn close_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_state = None;
        self.prompt_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.focus_editor(window, cx);
        cx.notify();
    }

    fn confirm_prompt(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.prompt_state.clone() else {
            return;
        };
        let value = self.prompt_input.read(cx).value().to_string();
        let value = value.trim().to_owned();
        if value.is_empty() {
            return;
        }
        match prompt.action {
            PromptAction::NewFile => match self.workspace.create_file(&value) {
                Ok(path) => {
                    self.workspace.refresh_file_index();
                    self.pending_open = Some(path);
                }
                Err(err) => self.show_toast(format!("新建文件失败：{err}")),
            },
            PromptAction::NewFolder => match self.workspace.create_dir(&value) {
                Ok(_) => self.workspace.refresh_file_index(),
                Err(err) => self.show_toast(format!("新建文件夹失败：{err}")),
            },
            PromptAction::Rename(path) => match self.workspace.rename(&path, &value) {
                Ok(_) => {
                    self.workspace.refresh_file_index();
                    for tab in &mut self.tabs {
                        if tab.path.as_deref() == Some(path.as_path())
                            && let Some(root) = self.workspace.root().map(Path::to_path_buf)
                        {
                            tab.path = Some(root.join(&value));
                        }
                    }
                }
                Err(err) => self.show_toast(format!("重命名失败：{err}")),
            },
            PromptAction::NewBranch => {
                let Some(root) = self.git.root.clone() else {
                    return;
                };
                match openstark_git::create_branch(&root, &value) {
                    Ok(()) => {
                        self.git.feedback = Some(format!("已切换到新分支 {value}"));
                        self.refresh_git(cx);
                    }
                    Err(err) => self.git.feedback = Some(format!("新建分支失败：{err}")),
                }
            }
            PromptAction::LspRename => {
                self.perform_rename(value, cx);
            }
            PromptAction::Shortcut(action) => {
                let normalized = value.trim().to_lowercase();
                if normalized.is_empty() {
                    self.show_toast("快捷键不能为空");
                } else {
                    *self.settings.shortcuts.get_mut(action) = normalized;
                    self.persist_settings();
                    crate::actions::rebind_shortcuts(&self.settings.shortcuts, cx);
                    self.show_toast(format!("已更新 {} 快捷键", action.label()));
                }
            }
        }
        self.prompt_state = None;
        cx.notify();
    }

    fn prompt_new_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_prompt(
            "新建分支（从当前分支创建并切换）",
            "分支名，如 feature/login",
            "",
            PromptAction::NewBranch,
            window,
            cx,
        );
    }

    fn checkout_branch_action(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if let Err(err) = openstark_git::checkout_branch(&root, &name) {
            self.show_toast(format!("切换分支失败：{err}"));
        }
        self.git.branch_popover = false;
        self.refresh_git(cx);
        cx.notify();
    }

    fn stash_save_action(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        match openstark_git::stash_save(&root, "openstark wip") {
            Ok(_) => {
                self.git.feedback = Some("已保存到 Stash".into());
            }
            Err(err) => self.git.feedback = Some(format!("Stash 失败：{err}")),
        }
        self.refresh_git(cx);
        cx.notify();
    }

    fn git_toggle_stage(&mut self, file: String, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        let staged = self
            .git
            .changes
            .iter()
            .find(|change| change.path.to_string_lossy().replace('\\', "/") == file)
            .is_some_and(|change| change.staged());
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

    fn git_rollback_file(&mut self, file: String, cx: &mut Context<Self>) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        match openstark_git::rollback_file(&root, &file) {
            Ok(()) => self.git.feedback = Some(format!("已回滚 {file}")),
            Err(err) => self.git.feedback = Some(format!("回滚失败：{err}")),
        }
        self.refresh_git(cx);
        cx.notify();
    }
}

impl Render for AppShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 处理快速打开选中的文件（渲染阶段才能拿到 window）
        if let Some(path) = self.pending_open.take() {
            self.overlay = OverlayMode::None;
            self.open_file(path, window, cx);
        }
        if let Some((state, edits)) = self.pending_edits.take() {
            let count = edits.len();
            state.update(cx, |state, cx| {
                state.apply_lsp_edits(&edits, window, cx);
            });
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                tab.dirty = true;
            }
            self.show_toast(format!("已应用 {count} 处编辑"));
        }
        let p = self.palette();
        let tabbar: gpui::AnyElement = self.render_tabbar(p, cx).into_any_element();
        let active = self.active_tab;
        let tab_info = self.tabs.get(active).map(|tab| {
            (
                tab.title.clone(),
                tab.path.clone(),
                tab.dirty,
                match &tab.content {
                    TabContent::Editor { language, .. } => {
                        TabVisual::Editor(language.display_name())
                    }
                    TabContent::Preview { kind, zoom, .. } => TabVisual::Preview(*kind, *zoom),
                    TabContent::Terminal { .. } => TabVisual::Terminal,
                    TabContent::Settings => TabVisual::Settings,
                    TabContent::GitCommit => TabVisual::GitCommit,
                    TabContent::Welcome => TabVisual::Welcome,
                },
            )
        });
        let (tab_title, tab_path, tab_dirty, tab_visual) =
            tab_info.unwrap_or((String::new(), None, false, TabVisual::Welcome));

        let breadcrumb: gpui::AnyElement = if let Some(path) = &tab_path {
            self.render_breadcrumb_for(path, &tab_title, p)
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let content: gpui::AnyElement = match tab_visual {
            TabVisual::Editor(language) => {
                let _ = language;
                let state = self.tabs.get(active).and_then(|tab| match &tab.content {
                    TabContent::Editor { state, .. } => Some(state.clone()),
                    _ => None,
                });
                match state {
                    Some(state) => div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .child(breadcrumb)
                        .child(
                            div()
                                .flex_1()
                                .min_h(px(0.))
                                .child(div().size_full().child(Editor::new(&state).size_full())),
                        )
                        .into_any_element(),
                    None => div().into_any_element(),
                }
            }
            TabVisual::Preview(kind, zoom) => {
                if kind == PreviewKind::Image {
                    let image = tab_path
                        .as_deref()
                        .and_then(crate::preview_image::load_native_image);
                    match image {
                        Some(data) => {
                            let src = gpui::ImageSource::from(std::sync::Arc::new(data));
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_h(px(0.))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(p.surface)
                                        .overflow_hidden()
                                        .child(
                                            gpui::img(src)
                                                .object_fit(gpui::ObjectFit::Contain)
                                                .size(px(480.) * zoom),
                                        ),
                                )
                                .into_any_element()
                        }
                        None => div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.surface)
                            .text_color(p.fg_muted)
                            .child("图片加载失败")
                            .into_any_element(),
                    }
                } else {
                    let view = self.tabs.get(active).and_then(|tab| match &tab.content {
                        TabContent::Preview { view, .. } => Some(view.clone()),
                        _ => None,
                    });
                    let inner: gpui::AnyElement = match view {
                        Some(view) => div().flex_1().min_h(px(0.)).child(view).into_any_element(),
                        None => div().into_any_element(),
                    };
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .child(
                            h_flex()
                                .h(px(34.))
                                .px(px(16.))
                                .gap(px(8.))
                                .items_center()
                                .border_b_1()
                                .border_color(p.border)
                                .text_color(p.fg_muted)
                                .text_size(px(12.))
                                .child(match kind {
                                    PreviewKind::Markdown => "Markdown 预览 · WebView2",
                                    PreviewKind::Html => "HTML 预览 · WebView2",
                                    PreviewKind::Image => "图片预览",
                                })
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .id("preview-scroll-sync")
                                        .px(px(8.))
                                        .py(px(2.))
                                        .rounded(px(6.))
                                        .bg(p.surface2)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.sync_editor_to_preview(window, cx);
                                        }))
                                        .child("同步滚动"),
                                ),
                        )
                        .child(inner)
                        .into_any_element()
                }
            }
            TabVisual::Terminal => {
                let sessions: Vec<Entity<TerminalView>> = self
                    .tabs
                    .get(active)
                    .and_then(|tab| match &tab.content {
                        TabContent::Terminal { sessions, .. } => Some(sessions.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let active_session = self
                    .tabs
                    .get(active)
                    .and_then(|tab| match &tab.content {
                        TabContent::Terminal { active, .. } => Some(*active),
                        _ => None,
                    })
                    .unwrap_or(0);

                let mut session_list = div()
                    .id("terminal-sessions")
                    .flex()
                    .flex_col()
                    .size_full()
                    .p(px(8.))
                    .gap(px(2.))
                    .overflow_hidden();
                for (index, _session) in sessions.iter().enumerate() {
                    let selected = index == active_session;
                    session_list = session_list.child(
                        div()
                            .id(("terminal-session-row", index))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(8.))
                            .py(px(5.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .when(selected, |this| this.bg(p.tint).text_color(p.accent_text))
                            .hover(move |style| style.bg(p.surface2))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(TabContent::Terminal { sessions, active }) = this
                                    .tabs
                                    .get_mut(this.active_tab)
                                    .map(|tab| &mut tab.content)
                                    && index < sessions.len()
                                {
                                    *active = index;
                                    sessions[index].update(cx, |view, cx| view.focus(window, cx));
                                }
                                cx.notify();
                            }))
                            .child(Icon::new(IconName::SquareTerminal).with_size(px(13.)))
                            .child(format!("终端 {}", index + 1)),
                    );
                }

                let active_view = sessions.get(active_session).cloned();
                let active_title = format!("终端 {} · ConPTY", active_session + 1);
                let inner: gpui::AnyElement = match active_view {
                    Some(view) => div().flex_1().min_h(px(0.)).child(view).into_any_element(),
                    None => div().into_any_element(),
                };

                let content = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .child(
                        h_flex()
                            .h(px(34.))
                            .px(px(16.))
                            .gap(px(8.))
                            .items_center()
                            .border_b_1()
                            .border_color(p.border)
                            .text_color(p.fg_muted)
                            .text_size(px(12.))
                            .child(active_title)
                            .child(div().flex_1())
                            .child(
                                div()
                                    .id("terminal-new-session")
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded(px(6.))
                                    .bg(p.surface2)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_terminal_session(window, cx);
                                    }))
                                    .child("新建终端"),
                            )
                            .child(
                                div()
                                    .id("terminal-clear")
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded(px(6.))
                                    .bg(p.surface2)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(TabContent::Terminal { sessions, active }) =
                                            this.tabs.get(this.active_tab).map(|tab| &tab.content)
                                            && let Some(view) = sessions.get(*active)
                                        {
                                            view.update(cx, |view, _| view.clear_screen());
                                        }
                                    }))
                                    .child("清空"),
                            ),
                    )
                    .child(inner);

                gpui_component::h_resizable("terminal-split")
                    .child(
                        gpui_component::resizable_panel()
                            .size(px(190.))
                            .size_range(px(120.)..px(420.))
                            .child(
                                div()
                                    .size_full()
                                    .bg(p.side_bg)
                                    .border_r_1()
                                    .border_color(p.border)
                                    .child(session_list),
                            ),
                    )
                    .child(gpui_component::resizable_panel().child(content))
                    .into_any_element()
            }
            TabVisual::Settings => div()
                .flex_1()
                .min_h(px(0.))
                .child(self.render_settings(p, cx))
                .into_any_element(),
            TabVisual::GitCommit => div()
                .flex_1()
                .min_h(px(0.))
                .child(self.render_git_commit(p, cx))
                .into_any_element(),
            TabVisual::Welcome => div()
                .flex_1()
                .min_h(px(0.))
                .child(self.render_welcome(p, cx))
                .into_any_element(),
        };

        let language = match tab_visual {
            TabVisual::Editor(name) => name,
            TabVisual::Preview(PreviewKind::Markdown, _) => "Markdown 预览",
            TabVisual::Preview(PreviewKind::Html, _) => "HTML 预览",
            TabVisual::Preview(PreviewKind::Image, _) => "图片预览",
            TabVisual::Terminal => "终端",
            TabVisual::Settings => "设置",
            TabVisual::GitCommit => "Git",
            TabVisual::Welcome => "",
        };
        let diagnostic_counts = tab_path
            .as_ref()
            .map(|path| {
                self.lsp
                    .diagnostic_counts(&openstark_lsp::path_to_uri(path))
            })
            .unwrap_or((0, 0));
        let space_width = self.settings.editor.tab_size;
        let workspace_name = self.workspace.name();

        let status_bar = h_flex()
            .h(px(STATUS_HEIGHT))
            .flex_shrink_0()
            .gap(px(12.))
            .items_center()
            .px(px(20.))
            .bg(p.side_bg)
            .border_t_1()
            .border_color(p.border)
            .text_color(p.fg2)
            .text_size(px(12.))
            .child(format!(
                "⊗ {}  ⚠ {}",
                diagnostic_counts.0, diagnostic_counts.1
            ))
            .child(div().flex_1())
            .child(if tab_dirty {
                "未保存".to_owned()
            } else {
                String::new()
            })
            .child(format!("本地 · {workspace_name}"))
            .child(format!("空格: {space_width}"))
            .child("UTF-8")
            .child("LF")
            .when(!language.is_empty(), |this| this.child(language));

        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .bg(p.bg)
            .child(tabbar)
            .child(content)
            .child(status_bar);

        let mut root = div()
            .id("app-root")
            .relative()
            .flex()
            .size_full()
            .bg(p.bg)
            .text_color(p.fg)
            .text_size(px(13.))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key_down(event, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SaveFile, _, cx| this.handle_save(cx)))
            .on_action(
                cx.listener(|this, _: &CloseTab, window, cx| this.handle_close_tab(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &NextTab, window, cx| this.handle_next_tab(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &PrevTab, window, cx| this.handle_prev_tab(window, cx)),
            )
            .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| {
                this.side_open = !this.side_open;
                this.focus_handle.focus(window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleFocusMode, window, cx| {
                this.focus_mode = !this.focus_mode;
                this.focus_handle.focus(window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CommandPalette, window, cx| {
                this.open_overlay(OverlayMode::Command, window, cx)
            }))
            .on_action(cx.listener(|this, _: &QuickOpen, window, cx| {
                this.open_overlay(OverlayMode::QuickOpen, window, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.open_settings_tab(cx)))
            .on_action(cx.listener(|this, _: &GitCommitWindow, _, cx| this.open_git_commit(cx)))
            .on_action(cx.listener(|this, _: &OpenFolder, _, cx| this.prompt_open_folder(cx)))
            .on_action(cx.listener(|this, _: &NewFile, _, cx| {
                if this.workspace.root().is_none() {
                    this.prompt_open_folder(cx);
                }
            }))
            .on_action(
                cx.listener(|this, _: &NewTerminal, window, cx| this.open_terminal(window, cx)),
            )
            .on_action(cx.listener(|this, _: &FindReferences, _, cx| {
                this.lsp_find_references(cx);
            }))
            .on_action(cx.listener(|this, _: &FormatDocument, _, cx| {
                this.lsp_format_document(cx);
            }))
            .on_action(cx.listener(|this, _: &RenameSymbol, window, cx| {
                this.lsp_start_rename(window, cx);
            }));

        if !self.focus_mode {
            root = root.child(self.render_activity(p, cx));
            if self.side_open {
                root = root.child(self.render_sidebar(p, cx));
            }
        }

        root = root.child(main);

        if self.menu_open {
            root = root.child(self.render_menu_popover(p, cx));
        }
        if self.overlay != OverlayMode::None {
            root = root.child(self.render_overlay(p, cx));
        }

        if let Some(locations) = self.references.clone() {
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
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .hover(move |style| style.bg(p.surface2))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.references = None;
                            this.jump_to_location(path.clone(), line, window, cx);
                            if let Some(TabContent::Editor { state, .. }) =
                                this.tabs.get(this.active_tab).map(|tab| &tab.content)
                            {
                                let state = state.clone();
                                state.update(cx, |state, cx| {
                                    state.set_cursor_position(
                                        gpui_component::input::Position::new(
                                            line as u32,
                                            col as u32,
                                        ),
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
                .bg(gpui::rgba(0x00000080))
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
                        .p(px(14.))
                        .rounded(px(16.))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("查找引用（{}）", locations.len())),
                        )
                        .child(list),
                );
            root = root.child(references_panel);
        }

        if self.prompt_state.is_some() {
            let title = self
                .prompt_state
                .as_ref()
                .map(|prompt| prompt.title)
                .unwrap_or("");
            let prompt_el = div()
                .id("prompt-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(120.))
                .bg(gpui::rgba(0x00000080))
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
                        .p(px(16.))
                        .rounded(px(16.))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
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
                                        .rounded(px(8.))
                                        .bg(p.surface2)
                                        .text_size(px(12.))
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
                                        .rounded(px(8.))
                                        .bg(p.accent)
                                        .text_color(gpui::white())
                                        .text_size(px(12.))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _window, cx| {
                                            this.confirm_prompt(cx);
                                        }))
                                        .child("确定"),
                                ),
                        ),
                );
            root = root.child(prompt_el);
        }

        if let Some(toast) = self.toast.clone() {
            let toast_el = div()
                .id("toast")
                .absolute()
                .bottom(px(40.))
                .left(px(50.))
                .flex()
                .items_center()
                .px(px(14.))
                .py(px(8.))
                .rounded(px(10.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .text_color(p.fg)
                .text_size(px(12.))
                .occlude()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toast = None;
                    cx.notify();
                }))
                .child(toast);
            root = root.child(toast_el);
        }
        root
    }
}

#[derive(Clone, Copy)]
enum TabVisual {
    Editor(&'static str),
    Preview(PreviewKind, f32),
    Terminal,
    Settings,
    GitCommit,
    Welcome,
}

impl AppShell {
    /// 同步编辑器滚动位置到当前预览（编辑器首行可见行对应的近似滚动位置）。
    fn sync_editor_to_preview(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let (view, preview_path) = match &tab.content {
            TabContent::Preview { view, .. } => (view.clone(), tab.path.clone()),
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

/// 文件树中的 Git 状态标色（IDEA 风格）：修改蓝、未跟踪橙、新增绿、删除红。
fn git_status_color(letter: char, p: Palette) -> gpui::Hsla {
    match letter {
        'A' => p.success,
        'M' => p.accent_text,
        'D' => p.danger,
        'C' => p.danger,
        _ => p.warn,
    }
}
