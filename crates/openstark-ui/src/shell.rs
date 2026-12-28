//! 应用外壳：沉浸式无标题栏，标签栏即顶栏；左侧 60px 应用工具栏 + 248px 侧栏 +
//! 主区（标签栏 / 面包屑 / 编辑区或面板 / 状态栏）。

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Div, Entity, FocusHandle, FontWeight, HighlightStyle, KeyDownEvent,
    MouseButton, MouseDownEvent, PathPromptOptions, Pixels, Render, ScrollStrategy, SharedString,
    Stateful, StyledText, Subscription, UniformListScrollHandle, Window, WindowAppearance,
    WindowControlArea, div, px, relative, uniform_list,
};
use gpui_component::input::{
    Editor, EditorState, Escape as InputEscape, Input, InputEvent, InputState,
    Replace as InputReplace, Search as InputSearch, TabSize, Textarea, TextareaState,
};
use gpui_component::switch::Switch;
use gpui_component::tooltip::Tooltip;
use gpui_component::{ElementExt as _, Icon, Sizable, h_flex};
use gpui_kit_assets::IconName;
use openstark_editor_core::LanguageKind;
use openstark_preview::markdown::{self, PreviewKind};
use openstark_search::{CancelFlag, SearchHit, SearchOptions};

use crate::actions::{
    CloseTab, CommandPalette, FindReferences, FormatDocument, GitCommitWindow, NewFile,
    NewTerminal, NextTab, OpenFolder, OpenSettings, PrevTab, QuickOpen, RenameSymbol, SaveFile,
    ToggleBlame, ToggleFocusMode, ToggleSidebar, ToggleSplitEditor,
};
use crate::knowledge::{KnowledgeBase, Shelf, list_shelves};
use crate::lsp_bridge::{self, LspManager};
use crate::outline::{self, Symbol, SymbolKind};
use crate::preview::PreviewView;
use crate::session::SessionState;
use crate::tasks::{self, Task};
use crate::upgrade::{self, UpgradeCheck, UpgradeState};
use openstark_remote::RemoteConnection;

use crate::remote::{ConnectForm, RemotePanelState, RemoteStatus};
use crate::settings::{Settings, ThemePreference, TypeFontOverride};
use crate::terminal::TerminalView;
use crate::theme::Palette;
use crate::workspace::{QuickOpenItem, Workspace, fuzzy_score};

/// 应用图标（按主题取亮色 / 暗色版本）。
fn app_icon_image(dark: bool) -> gpui::ImageSource {
    const DARK_PNG: &[u8] = include_bytes!("../../../assets/icons/app-256.png");
    const LIGHT_PNG: &[u8] = include_bytes!("../../../assets/icons/app-light-256.png");
    let bytes = if dark { DARK_PNG } else { LIGHT_PNG };
    gpui::ImageSource::from(std::sync::Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        bytes.to_vec(),
    )))
}

/// 左侧面板。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// 资源管理器。
    Files,
    /// 搜索。
    Search,
    /// 源代码管理。
    Git,
    /// 知识库。
    Knowledge,
    /// 远程资源管理器。
    Remote,
    /// 大纲。
    Outline,
    /// 任务。
    Tasks,
    /// 问题（LSP 诊断汇总）。
    Problems,
}

impl Panel {
    const ALL: [Panel; 8] = [
        Panel::Files,
        Panel::Search,
        Panel::Git,
        Panel::Knowledge,
        Panel::Remote,
        Panel::Outline,
        Panel::Tasks,
        Panel::Problems,
    ];

    fn title(self) -> &'static str {
        match self {
            Panel::Files => "资源管理器",
            Panel::Search => "搜索",
            Panel::Git => "源代码管理",
            Panel::Knowledge => "知识库",
            Panel::Remote => "远程资源管理器",
            Panel::Outline => "大纲",
            Panel::Tasks => "任务",
            Panel::Problems => "问题",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Panel::Files => IconName::Folder,
            Panel::Search => IconName::Search,
            Panel::Git => IconName::GitBranch,
            Panel::Knowledge => IconName::BookOpen,
            Panel::Remote => IconName::Server,
            Panel::Outline => IconName::ListTree,
            Panel::Tasks => IconName::Play,
            Panel::Problems => IconName::TriangleAlert,
        }
    }
}

/// Markdown 显示模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MdMode {
    /// 渲染预览。
    #[default]
    Preview,
    /// 源码模式。
    Source,
    /// 左源码右预览。
    Split,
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
        /// 锁定后预览页滚动不再反向同步编辑器。
        locked: bool,
        /// HTML 预览是否显示源码。
        show_source: bool,
        /// Markdown 显示模式（源码 / 预览 / 分屏）。
        md_mode: MdMode,
    },
    /// 外部链接浏览器标签（地址栏 + 开发人员工具）。
    Browser {
        /// WebView2 浏览器视图。
        view: Entity<PreviewView>,
        /// 当前地址。
        url: String,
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
    /// 左右分屏：两个可编辑文件（右栏可切换）。
    SplitEditor {
        /// 左栏编辑器。
        left: Entity<EditorState>,
        /// 左栏语言。
        left_language: LanguageKind,
        /// 左栏文件路径。
        left_path: Option<PathBuf>,
        /// 右栏编辑器。
        right: Entity<EditorState>,
        /// 右栏语言。
        right_language: LanguageKind,
        /// 右栏文件路径。
        right_path: Option<PathBuf>,
    },
    /// 欢迎页（未打开文件时的空态）。
    Welcome,
}

/// 远端文件标识：所属连接与相对路径。
#[derive(Debug, Clone)]
pub struct RemoteTarget {
    /// 所属连接（用于匹配当前会话与状态栏）。
    pub connection: openstark_remote::RemoteConnection,
    /// 相对工作区根的路径（正斜杠）。
    pub relative: String,
}

/// 活动编辑器信息：(状态、语言、路径、光标字节偏移、远端来源)。
type ActiveEditor = (
    Entity<EditorState>,
    LanguageKind,
    PathBuf,
    usize,
    Option<RemoteTarget>,
);

/// 一个标签页。
pub struct Tab {
    /// 稳定标识。
    pub id: usize,
    /// 标签标题。
    pub title: String,
    /// 关联的文件路径（编辑器与预览；设置/终端/欢迎页为 None）。
    pub path: Option<PathBuf>,
    /// 远端文件来源；`None` 表示本地文件。
    pub remote: Option<RemoteTarget>,
    /// 文件是否未保存。
    pub dirty: bool,
    /// 是否为临时预览标签（单击打开；双击固定）。
    pub transient: bool,
    /// Markdown 编辑器内嵌预览视图（按需创建）。
    pub md_preview: Option<Entity<PreviewView>>,
    /// Markdown 编辑器显示模式（源码 / 预览 / 编辑分屏）。
    pub md_mode: MdMode,
    /// 本文件是否开启自动换行（`None` 表示沿用全局默认）。
    pub word_wrap: Option<bool>,
    /// 本文件的字符集（UTF-8 / GBK / UTF-16LE），仅作用于该文件。
    pub encoding: String,
    /// 本文件的换行符（LF / CRLF），仅作用于该文件。
    pub eol: String,
    /// 本文件的缩进空格数，仅作用于该文件。
    pub tab_size: usize,
    /// 内容。
    pub content: TabContent,
}

impl Tab {
    /// 当前标签生效的自动换行：局部覆盖优先，否则用全局默认。
    fn effective_word_wrap(&self, global: bool) -> bool {
        self.word_wrap.unwrap_or(global)
    }
}

/// 诊断严重度转为数字编码（1 错误 / 2 警告 / 3 信息 / 4 提示）。
fn severity_code(severity: Option<lsp_types::DiagnosticSeverity>) -> u8 {
    match severity {
        Some(lsp_types::DiagnosticSeverity::ERROR) => 1,
        Some(lsp_types::DiagnosticSeverity::WARNING) => 2,
        Some(lsp_types::DiagnosticSeverity::INFORMATION) => 3,
        Some(lsp_types::DiagnosticSeverity::HINT) => 4,
        _ => 1,
    }
}

/// 问题面板条目（来自本地或远端 LSP 诊断）。
struct ProblemItem {
    path: PathBuf,
    relative: String,
    line: usize,
    column: usize,
    /// 1 错误 / 2 警告 / 3 信息 / 4 提示。
    severity: u8,
    message: String,
    remote: bool,
}

/// 覆盖层（命令面板 / 快速打开）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMode {
    /// 命令面板。
    Command,
    /// 快速打开文件。
    QuickOpen,
    /// 为分屏右栏选择文件。
    SplitOpen,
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
    OpenKnowledge,
    OpenRemote,
    OpenOutline,
    OpenTasks,
    ToggleSplit,
    ToggleBlame,
    CheckUpgrade,
    OpenRecent,
    About,
}

/// 编辑器内查找条状态（Ctrl+F / Ctrl+H）。
#[derive(Default)]
struct FindBarState {
    /// 查找条是否展开。
    open: bool,
    /// 是否展开替换行。
    replace_open: bool,
    /// 区分大小写（默认关闭，即不区分）。
    case_sensitive: bool,
    /// 全词匹配。
    whole_word: bool,
    /// 当前查找所作用的编辑器（活动标签的主编辑器）。
    target: Option<Entity<EditorState>>,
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
    /// 命中是否来自远端工作区（路径为远端相对路径）。
    remote: bool,
    /// 进行中的远端搜索任务 id。
    remote_task: Option<u64>,
    /// 结果是否按文件分组展示（默认按文件分组，可切换到平铺列表）。
    tree: bool,
    /// 树形显示时已折叠的文件。
    collapsed: std::collections::HashSet<PathBuf>,
    /// 搜索按钮 loading 动画的当前帧。
    spinner: usize,
    /// 是否展开「包含 / 排除文件」输入框。
    more: bool,
    /// 文件名或相对路径匹配查询的文件（仅本地工作区）。
    name_hits: Vec<PathBuf>,
    /// 「文件名匹配」分组是否折叠。
    names_collapsed: bool,
}

impl SearchPanelState {
    /// 新搜索面板默认按文件分组展示（与 VS Code 搜索结果一致）。
    fn new() -> Self {
        Self {
            tree: true,
            name_hits: Vec::new(),
            ..Self::default()
        }
    }
}

/// 搜索按钮 loading 动画的帧序列。
const SEARCH_SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// 待确认的操作。
#[derive(Clone)]
struct ConfirmRequest {
    title: &'static str,
    message: String,
    action: ConfirmAction,
    /// 可选第二操作（如更新项目时的「变基」）。
    alternate: Option<(&'static str, ConfirmAction)>,
    /// 是否以单选形式在 `action` 与 `alternate` 间二选一（如更新项目的合并 / 变基）。
    choose: bool,
}

impl ConfirmRequest {
    fn new(title: &'static str, message: String, action: ConfirmAction) -> Self {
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
enum ConfirmAction {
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
}

/// Git 提交窗口状态。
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
    /// 分支弹框中已折叠的分组（`recent` / `local` / `remote` / `tags`）与远端目录。
    branch_collapsed: std::collections::HashSet<String>,
    /// 最近签出的本地分支（最新在前，最多 5 个）。
    branch_recent: Vec<String>,
    /// 当前打开的分支行右侧子菜单：分支全名、是否当前分支、所属远端。
    branch_menu: Option<(String, bool, Option<String>)>,
    log: Vec<openstark_git::CommitInfo>,
    stashes: Vec<openstark_git::StashInfo>,
    feedback: Option<String>,
    root: Option<PathBuf>,
    loaded: bool,
    /// 提交历史搜索关键字。
    log_query: String,
    /// 提交历史搜索结果（空表示显示最近提交）。
    log_filtered: Vec<openstark_git::CommitInfo>,
    /// 是否启用逐行 Blame。
    blame_enabled: bool,
    /// Blame 结果（行号 -> 提交摘要）。
    blame_lines: Vec<openstark_git::BlameLine>,
    /// Blame 对应的文件路径。
    blame_file: Option<String>,
    /// 交互式 rebase 待办（`Some` 时显示待办编辑弹层）。
    rebase_todos: Option<Vec<openstark_git::RebaseTodo>>,
    /// 交互式 rebase 的基线引用（如 `main` / `HEAD~3`）。
    rebase_base: Option<String>,
    /// 是否修改上次提交（amend）。
    amend: bool,
    /// Diff 是否忽略空白差异。
    ignore_whitespace: bool,
    /// Git 仓库根目录（与工作区根目录不同时，变更路径相对于仓库根）。
    repo_root: Option<PathBuf>,
    /// Git 侧栏折叠的文件夹路径。
    collapsed_folders: std::collections::HashSet<String>,
    /// Git 侧栏「未提交」分组是否折叠。
    tracked_collapsed: bool,
    /// Git 侧栏「未管理」分组是否折叠。
    untracked_collapsed: bool,
    /// Diff 中已展开的未改动片段序号。
    diff_expanded: std::collections::HashSet<usize>,
    /// 是否展开全部未改动片段。
    diff_expand_all: bool,
    /// 当前定位到的差异块下标。
    diff_change_cursor: usize,
    /// 「更多」菜单是否展开。
    diff_menu_open: bool,
}

impl Default for GitCommitState {
    fn default() -> Self {
        Self {
            selected_tab: 0,
            message: SharedString::default(),
            diff: None,
            changes: Vec::new(),
            checked: std::collections::HashSet::new(),
            side_by_side: true,
            selected_file: None,
            branch: String::new(),
            branches: Vec::new(),
            branch_popover: false,
            branch_collapsed: std::collections::HashSet::new(),
            branch_recent: Vec::new(),
            branch_menu: None,
            log: Vec::new(),
            stashes: Vec::new(),
            feedback: None,
            root: None,
            loaded: false,
            log_query: String::new(),
            log_filtered: Vec::new(),
            blame_enabled: false,
            blame_lines: Vec::new(),
            blame_file: None,
            rebase_todos: None,
            rebase_base: None,
            amend: false,
            ignore_whitespace: false,
            repo_root: None,
            collapsed_folders: std::collections::HashSet::new(),
            tracked_collapsed: false,
            untracked_collapsed: false,
            diff_expanded: std::collections::HashSet::new(),
            diff_expand_all: false,
            diff_change_cursor: 0,
            diff_menu_open: false,
        }
    }
}

/// 输入弹层（新建文件/文件夹、重命名、新建分支）。
#[derive(Debug, Clone)]
enum PromptAction {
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
}

/// 轻量输入弹层的状态。
#[derive(Debug, Clone)]
struct InputPrompt {
    title: SharedString,
    action: PromptAction,
}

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
    pub searching: bool,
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
    /// 当前知识库下的笔记绝对路径。
    pub fn knowledge_note_path(&self, relative: &str) -> PathBuf {
        self.knowledge.note_path(relative)
    }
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
    find_query: Entity<InputState>,
    find_replace: Entity<InputState>,
    find: FindBarState,
    search_include: Entity<InputState>,
    search_exclude: Entity<InputState>,
    search: SearchPanelState,
    git: GitCommitState,
    git_message: Entity<TextareaState>,
    /// Git 侧栏提交信息框（与提交窗口分开持有，避免同一 TextareaState 出现在两个位置触发焦点冲突）。
    git_sidebar_message: Entity<TextareaState>,
    git_branch_filter: Entity<InputState>,
    prompt_input: Entity<InputState>,
    prompt_state: Option<InputPrompt>,
    knowledge: KnowledgeState,
    remote: RemotePanelState,
    remote_name_input: Entity<InputState>,
    remote_group_input: Entity<InputState>,
    remote_host_input: Entity<InputState>,
    remote_port_input: Entity<InputState>,
    remote_identity_input: Entity<InputState>,
    remote_path_input: Entity<InputState>,
    /// 远端 LSP 客户端：语言 -> 转发客户端。
    remote_lsp: std::collections::HashMap<openstark_lsp::ServerKind, lsp_bridge::RemoteLspClient>,
    /// 远端 LSP 就绪通道：语言 -> 初始化完成信号。
    remote_lsp_ready:
        std::collections::HashMap<openstark_lsp::ServerKind, async_channel::Receiver<()>>,
    /// 远端 LSP 文档版本计数：URI -> version。
    remote_docs: std::collections::HashMap<String, i32>,
    /// 远端诊断：URI -> 诊断列表。
    remote_diagnostics: std::collections::HashMap<String, Vec<lsp_types::Diagnostic>>,
    lsp: LspManager,
    toast: Option<ToastState>,
    /// 通知历史（最新在前，最多 30 条）。
    notifications: Vec<NotificationEntry>,
    /// 通知序号。
    notification_seq: u64,
    /// 通知历史弹层是否展开。
    notifications_open: bool,
    /// 通知历史弹层尺寸（宽, 高）。
    notif_size: (f32, f32),
    /// 通知弹层拖动改尺寸起点：(鼠标 x, 鼠标 y, 起始宽, 起始高, 轴向 0 宽 / 1 高 / 2 宽高)。
    notif_resize_origin: Option<(f32, f32, f32, f32, u8)>,
    subscriptions: Vec<Subscription>,
    pending_open: Option<PathBuf>,
    /// LSP 查找引用结果列表（弹出面板）。
    references: Option<Vec<lsp_types::Location>>,
    /// 重命名目标：文件路径与光标位置（UTF-16）。
    rename_target: Option<(PathBuf, lsp_types::Position)>,
    /// 重命名目标是否位于远端。
    rename_remote: Option<RemoteTarget>,
    /// 待应用的格式化 / 重命名结果（在渲染阶段用 Window 应用）。
    pending_edits: Option<(Entity<EditorState>, Vec<lsp_types::TextEdit>)>,
    /// 知识库搜索输入框。
    knowledge_search_input: Entity<InputState>,
    /// 待打开的预览文件（如 wikilink 跳转，渲染阶段打开）。
    pending_preview: Option<PathBuf>,
    /// 已读取的远端文件内容（相对路径, 文本），渲染阶段创建编辑器标签。
    pending_remote_editor: Option<(String, String)>,
    /// 远端文件打开后要定位的行（相对路径, 行号 0 起）。
    pending_remote_line: Option<(String, usize)>,
    /// 远端提交完成后在渲染阶段清空提交信息框。
    pending_clear_commit_message: bool,
    /// 大纲符号列表。
    outline_symbols: Vec<Symbol>,
    /// 大纲对应文件（用于点击跳转）。
    outline_path: Option<PathBuf>,
    /// 会话与最近工作区状态。
    session: SessionState,
    /// 可选任务列表。
    tasks: Vec<Task>,
    /// 最近一次升级检查结果。
    upgrade_check: Option<UpgradeCheck>,
    /// 升级检查进行中。
    upgrade_checking: bool,
    /// 任务运行记录反馈。
    task_feedback: Option<String>,
    /// 待处理的分屏切换（渲染阶段创建右栏 EditorState）。
    pending_split: bool,
    /// 待加载到分屏右栏的文件（渲染阶段创建 EditorState）。
    pending_split_right: Option<PathBuf>,
    /// 远端文件监听：是否需要刷新。
    remote_fs_dirty: bool,
    /// 上次因远端文件变化刷新的时间（防抖）。
    remote_fs_last_reload: Option<std::time::Instant>,
    /// 括号匹配高亮：编辑器实体 -> (上次光标偏移, 高亮集合)。
    bracket_marks: std::collections::HashMap<
        gpui::EntityId,
        (usize, gpui_component::input::RangeDecorationCollection),
    >,
    /// 设置页左侧分类下标。
    settings_category: usize,
    /// 设置页已展开子项的二级分类（每个分类各自记住展开的子项，可同时展开）。
    settings_subs: Vec<Option<usize>>,
    /// 待跳转的设置子分类（一级分类下标, 子分类下标）。
    settings_sub_jump: Option<(usize, usize)>,
    /// 设置页左侧已展开子项的一级分类集合（可同时展开多个分类）。
    settings_expanded: Vec<bool>,
    /// 设置页正文滚动位置。
    settings_scroll: gpui::ScrollHandle,
    /// 侧栏当前宽度（px）。
    sidebar_width: f32,
    /// 侧栏拖动起点：(起始鼠标 x, 起始宽度)。
    sidebar_drag_origin: Option<(f32, f32)>,
    /// 资源管理器滚动位置（用于绘制常显滚动条）。
    explorer_scroll: gpui::ScrollHandle,
    /// 搜索面板结果列表滚动位置（侧栏悬停时显示自定义滚动条）。
    search_scroll: gpui::ScrollHandle,
    /// Git 侧栏更改/历史列表滚动位置（悬停显示自定义滚动条）。
    git_scroll: gpui::ScrollHandle,
    /// Git 变更页并排差异模型（随选中文件重建）。
    git_diff_model: Option<Rc<crate::git_diff::GitDiff>>,
    /// 按当前折叠/展开状态生成的差异视图行（缓存，随状态重建）。
    git_diff_view: Rc<crate::git_diff::GitDiffView>,
    /// 变更页差异列表滚动位置。
    git_diff_scroll: UniformListScrollHandle,

    /// 待定位到文件树中的路径（渲染时滚动到该行）。
    reveal_target: Option<PathBuf>,
    /// 资源管理器当前选中的路径。
    explorer_selected: Option<PathBuf>,
    /// 当前打开的右键菜单。
    context_menu: Option<ContextMenu>,
    /// 当前悬停的标签下标（悬停时显示关闭按钮）。
    tab_hover: Option<usize>,
    /// 更多标签下拉中悬停的标签下标（悬停时显示关闭按钮）。
    tab_overflow_hover: Option<usize>,
    /// 标签栏当前可容纳的标签数（渲染阶段按窗口宽度计算）。
    visible_tab_count: usize,
    /// 最后一个可见标签是否压缩到剩余宽度（剩余空间够它一半时）。
    tab_squeeze: bool,
    /// 压缩标签的宽度（px，仅 `tab_squeeze` 时有效）。
    tab_squeeze_width: f32,
    /// 待确认的切换工作区目标（确认后在此窗口替换或在新窗口打开）。
    workspace_switch: Option<WorkspaceTarget>,
    /// 待确认的危险操作（确认框显示期间为 `Some`）。
    confirm: Option<ConfirmRequest>,
    /// 确认框单选组当前选中项（`false` = 主操作「合并」，`true` = 备选操作「变基」）。
    confirm_choice: bool,
    /// 最近一帧的窗口可视高度（px），用于让靠近底部的右键菜单向上展开。
    viewport_height: f32,
    /// 图片预览平移偏移（px）。
    image_pan: (f32, f32),
    /// 图片拖动起点（鼠标坐标与起始偏移）。
    image_pan_origin: Option<(f32, f32, (f32, f32))>,
    /// 图片是否正在拖动（用于光标样式）。
    image_dragging: bool,
    /// 标签溢出下拉是否展开。
    tab_overflow_open: bool,
    /// 侧栏是否被鼠标悬停（用于滚动条随移入/移出显隐）。
    side_hovered: bool,
    /// 底栏显示的字符集（点击可切换）。
    status_encoding: String,
    /// 底栏显示的换行符（点击可切换）。
    status_eol: String,
    /// 应用内安装包下载状态（进行中或最近一次结果）。
    upgrade_download: Option<UpgradeDownloadState>,
    /// 主菜单当前展开的二级分组（None 表示只显示一级）。
    menu_sub: Option<&'static str>,
    /// 设置页语言服务器路径输入框（顺序同 `ServerKind::ALL`）。
    settings_lsp_inputs: Vec<Entity<InputState>>,
    /// 设置页终端 Shell 输入框。
    settings_shell_input: Entity<InputState>,
    /// 设置页编辑器字体输入框（保留用于自定义输入场景）。
    settings_font_input: Entity<InputState>,
    /// 字体下拉：`None` 收起 / `Some(FontDropdown::Editor)` 编辑器字体 / `Some(FontDropdown::Ui)` 界面字体。
    font_dropdown: Option<FontDropdown>,
    /// 编辑器字体下拉触发器的屏幕坐标 bounds（prepaint 时记录，用于定位弹层）。
    editor_font_anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Git 分支选择按钮与分支行子菜单箭头的 bounds（用于根层分支弹框定位）。
    git_branch_anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    git_branch_menu_anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// 界面字体下拉触发器的屏幕坐标 bounds。
    ui_font_anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// 状态栏下拉：`Some(0)` 缩进 / `Some(1)` 字符集 / `Some(2)` 换行符。
    status_dropdown: Option<u8>,
    /// 内存详细查看器是否展开。
    memory_panel_open: bool,
    /// 内存查看器快照（进程名, 工作集 MB），按占用降序。
    memory_processes: Vec<(String, f32)>,
    /// 切换字符集后待替换的编辑器文本（渲染阶段应用，需要 window）。
    pending_reload_text: Option<String>,
    /// 设置页语言服务器状态快照（语言服务器, 是否运行中, 失败原因）。
    settings_lsp_statuses: Vec<(openstark_lsp::ServerKind, bool, String)>,
    /// 提交信息补全候选项（输入 `@` 触发；空表示未打开）。
    commit_suggestions: Vec<String>,
    /// 当前活动编辑器的诊断摘要（错误数, 警告数, 首条消息）。
    active_diagnostics: (usize, usize, String),
    /// 已提示过「未检测到语言服务器」的语言，避免同一语言反复提示。
    lsp_missing_notified: Vec<LanguageKind>,
    /// 本机已安装的等宽字体家族（启动时探测，供字体下拉候选与默认值使用）。
    available_mono_fonts: Vec<String>,
    /// 本机已安装的界面字体家族（顺序见 `KNOWN_UI_FAMILIES`）。
    available_ui_fonts: Vec<String>,
}

impl AppShell {
    /// 创建外壳视图并聚焦窗口根节点（接收快捷键）。
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let data_dir = std::env::current_exe().ok().map(|exe| {
            resolve_data_dir(
                &exe,
                std::env::var_os("OPENSTARK_DATA_DIR")
                    .map(PathBuf::from)
                    .as_deref(),
            )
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
        let search_include = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("包含文件（如 *.java, src/**）")
                .clean_on_escape()
        });
        // 查找框内回车直接搜索
        cx.subscribe_in(
            &search_query,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.run_search(cx);
                }
            },
        )
        .detach();
        let search_exclude = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("排除文件（如 target/**, *.min.js）")
                .clean_on_escape()
        });
        let find_query = cx.new(|cx| InputState::new(window, cx).placeholder("查找…"));
        let find_replace = cx.new(|cx| InputState::new(window, cx).placeholder("替换为…"));
        let git_message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("提交信息")
                .rows(4)
        });
        let git_sidebar_message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("提交信息")
                .rows(3)
        });
        let git_branch_filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("搜索分支与操作…")
                .clean_on_escape()
        });

        let prompt_input = cx.new(|cx| InputState::new(window, cx).placeholder(""));
        let remote_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("显示名称（可选）"));
        let remote_group_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("分组（如 生产环境）"));
        let remote_host_input = cx.new(|cx| InputState::new(window, cx).placeholder("user@host"));
        let remote_port_input = cx.new(|cx| InputState::new(window, cx).placeholder("22（可选）"));
        let remote_identity_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("SSH 私钥文件路径（可选，默认使用 ssh 密钥/agent）")
        });
        let remote_path_input = cx.new(|cx| InputState::new(window, cx).placeholder("/srv/app"));
        let knowledge_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("搜索知识库…")
                .clean_on_escape()
        });
        let settings_lsp_inputs: Vec<Entity<InputState>> = openstark_lsp::ServerKind::ALL
            .iter()
            .map(|kind| {
                let value = settings.lsp.get(*kind).unwrap_or("").to_owned();
                let placeholder = format!("自动探测：{}", kind.executable());
                let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
                input.update(cx, |state, cx| state.set_value(value, window, cx));
                input
            })
            .collect();
        let settings_shell_value = settings.terminal.shell.clone();
        let settings_shell_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("自动（powershell.exe）"));
        settings_shell_input.update(cx, |state, cx| {
            state.set_value(settings_shell_value, window, cx);
        });
        let settings_font_value = settings.editor.font_family.clone();
        let settings_font_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("JetBrains Mono"));
        settings_font_input.update(cx, |state, cx| {
            state.set_value(settings_font_value, window, cx);
        });
        let knowledge_root = data_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("data"))
            .join("knowledge");
        let _ = std::fs::create_dir_all(&knowledge_root);
        let shelves = list_shelves(&knowledge_root);
        let remote = RemotePanelState::load(data_dir.as_deref());

        let sidebar_width = settings.appearance.sidebar_width.clamp(180., 460.);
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
            find_query,
            find_replace,
            find: FindBarState::default(),
            search_include,
            search_exclude,
            search: SearchPanelState::new(),
            git: GitCommitState::default(),
            git_message,
            git_sidebar_message,
            git_branch_filter,
            prompt_input,
            prompt_state: None,
            knowledge: KnowledgeState {
                root: knowledge_root,
                shelves,
                shelf: None,
                kb: KnowledgeBase::default(),
                selected: None,
                tag: None,
                search_query: String::new(),
                search_results: Vec::new(),
                searching: false,
            },
            remote,
            remote_name_input,
            remote_group_input,
            remote_host_input,
            remote_port_input,
            remote_identity_input,
            remote_path_input,
            remote_lsp: std::collections::HashMap::new(),
            remote_lsp_ready: std::collections::HashMap::new(),
            remote_docs: std::collections::HashMap::new(),
            remote_diagnostics: std::collections::HashMap::new(),
            knowledge_search_input,
            pending_preview: None,
            pending_remote_editor: None,
            pending_remote_line: None,
            pending_clear_commit_message: false,
            outline_symbols: Vec::new(),
            outline_path: None,
            session: SessionState::default(),
            tasks: Vec::new(),
            upgrade_check: None,
            upgrade_checking: false,
            task_feedback: None,
            pending_split: false,
            pending_split_right: None,
            remote_fs_dirty: false,
            remote_fs_last_reload: None,
            bracket_marks: std::collections::HashMap::new(),
            settings_category: 0,
            sidebar_width,
            sidebar_drag_origin: None,
            settings_subs: vec![None; SETTINGS_CATEGORIES.len()],
            settings_sub_jump: None,
            settings_expanded: {
                let mut expanded = vec![false; SETTINGS_CATEGORIES.len()];
                expanded[0] = true;
                expanded
            },
            settings_scroll: gpui::ScrollHandle::new(),
            explorer_scroll: gpui::ScrollHandle::new(),
            search_scroll: gpui::ScrollHandle::new(),
            git_scroll: gpui::ScrollHandle::new(),
            git_diff_model: None,
            git_diff_view: Rc::new(crate::git_diff::GitDiffView::default()),
            git_diff_scroll: UniformListScrollHandle::new(),
            reveal_target: None,
            explorer_selected: None,
            context_menu: None,
            tab_hover: None,
            tab_overflow_hover: None,
            visible_tab_count: 6,
            tab_squeeze: false,
            tab_squeeze_width: 0.,
            workspace_switch: None,
            confirm: None,
            confirm_choice: false,
            viewport_height: 0.,
            image_pan: (0., 0.),
            image_pan_origin: None,
            image_dragging: false,
            tab_overflow_open: false,
            side_hovered: false,
            status_encoding: "UTF-8".to_owned(),
            status_eol: "LF".to_owned(),
            upgrade_download: None,
            menu_sub: None,
            settings_lsp_inputs,
            settings_shell_input,
            settings_font_input,
            font_dropdown: None,
            editor_font_anchor: Rc::new(Cell::new(None)),
            git_branch_anchor: Rc::new(Cell::new(None)),
            git_branch_menu_anchor: Rc::new(Cell::new(None)),
            ui_font_anchor: Rc::new(Cell::new(None)),
            status_dropdown: None,
            memory_panel_open: false,
            memory_processes: Vec::new(),
            pending_reload_text: None,
            settings_lsp_statuses: Vec::new(),
            commit_suggestions: Vec::new(),
            active_diagnostics: (0, 0, String::new()),
            lsp_missing_notified: Vec::new(),
            available_mono_fonts: Vec::new(),
            available_ui_fonts: Vec::new(),
            lsp: LspManager::new(),
            toast: None,
            notifications: Vec::new(),
            notification_seq: 0,
            notifications_open: false,
            notif_size: (320., 360.),
            notif_resize_origin: None,
            subscriptions: Vec::new(),
            pending_open: None,
            references: None,
            rename_target: None,
            rename_remote: None,
            pending_edits: None,
        };
        shell.active_tab = 0;
        shell.available_mono_fonts = detect_mono_fonts(cx);
        shell.available_ui_fonts = detect_ui_fonts(cx);
        shell.subscribe_inputs(window, cx);
        shell.settings_lsp_statuses = shell
            .lsp
            .statuses()
            .into_iter()
            .map(|(kind, running)| {
                let failure = shell.lsp.failure(kind).unwrap_or("").to_owned();
                (kind, running, failure)
            })
            .collect();
        shell.start_lsp_poll(cx);
        cx.on_app_quit(|this, _cx| {
            this.persist_session();
            async {}
        })
        .detach();
        if let Some(data_dir) = shell.data_dir.clone() {
            shell.session = SessionState::load(&data_dir);
        }
        // 命令行参数：`OpenStark <文件夹或文件>`
        let mut opened_from_args = false;
        if let Some(arg) = std::env::args().nth(1) {
            let path = PathBuf::from(arg);
            if path.is_dir() {
                shell.open_folder(path, cx);
                opened_from_args = true;
            } else if path.is_file() {
                if let Some(parent) = path.parent() {
                    shell.open_folder(parent.to_path_buf(), cx);
                }
                shell.pending_open = Some(path);
                opened_from_args = true;
            }
        }
        if !opened_from_args {
            shell.restore_session(window, cx);
        }
        shell.spawn_upgrade_prefetch(cx);
        shell
    }

    /// 当前是否已打开工作区（本地目录、远程会话或仍有标签页）。
    fn has_open_workspace(&self) -> bool {
        self.workspace.root().is_some() || self.remote.session.is_some() || !self.tabs.is_empty()
    }

    /// 请求打开本地工作区：当前没有打开任何工作区时直接打开；
    /// 否则弹确认框，由用户选择在此窗口替换还是在新窗口打开。
    fn request_open_folder(&mut self, root: PathBuf, cx: &mut Context<Self>) {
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

    /// 请求连接远程工作区：规则同 `request_open_folder`（远程工作区只支持在此窗口打开）。
    fn request_connect_remote(&mut self, connection: RemoteConnection, cx: &mut Context<Self>) {
        if !self.has_open_workspace() {
            self.connect_remote(connection, cx);
            return;
        }
        self.workspace_switch = Some(WorkspaceTarget::Remote(connection));
        cx.notify();
    }

    fn cancel_workspace_switch(&mut self, cx: &mut Context<Self>) {
        self.workspace_switch = None;
        cx.notify();
    }

    /// 确认在此窗口打开：替换当前工作区。
    fn open_workspace_here(&mut self, cx: &mut Context<Self>) {
        match self.workspace_switch.take() {
            Some(WorkspaceTarget::Local(root)) => self.open_folder(root, cx),
            Some(WorkspaceTarget::Remote(connection)) => self.connect_remote(connection, cx),
            None => (),
        }
    }

    /// 确认在新窗口打开：启动新进程打开目标工作区，当前窗口保持不变。
    fn open_workspace_in_new_window(&mut self, cx: &mut Context<Self>) {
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

    fn palette(&self) -> Palette {
        Palette::for_dark(self.dark)
    }

    /// 是否有浮层盖在主区内容之上。
    ///
    /// 浮层统一绘制在根容器的最后层，而 WebView2 是独立原生子窗口，gpui 元素无法盖住它；
    /// 因此所有根层浮层都必须在 `sync_preview_visibility` 中触发隐藏预览窗口。
    /// 新增根层浮层（绝对定位绘制在 `main` 之后）时，必须在这里登记。
    fn floating_overlays_closed(&self) -> bool {
        !self.notifications_open
            && !self.menu_open
            && self.overlay == OverlayMode::None
            && self.prompt_state.is_none()
            && self.workspace_switch.is_none()
            && self.confirm.is_none()
            && self.context_menu.is_none()
            && !self.tab_overflow_open
            && self.font_dropdown.is_none()
            && self.status_dropdown.is_none()
            && !self.memory_panel_open
            && self.remote.form.is_none()
            && self.git.rebase_todos.is_none()
            && self.references.is_none()
            && self.toast.is_none()
    }

    /// 仅让当前激活标签的预览子窗口可见，避免 WebView2 遮挡其它标签内容或根层浮层。
    ///
    /// 在每次 `render` 开头调用，由统一状态推导可见性，而不是依赖每个事件回调各自同步；
    /// 这样右键菜单、下拉框等任何浮层出现时都会自动隐藏 WebView2。
    fn sync_preview_visibility(&self, cx: &mut Context<Self>) {
        let active = self.active_tab;
        let overlays_closed = self.floating_overlays_closed();
        let mut apply = |view: &Entity<PreviewView>, visible: bool| {
            if view.read(cx).is_active() != visible {
                view.update(cx, |view, _| view.set_active(visible));
            }
        };
        for (i, tab) in self.tabs.iter().enumerate() {
            if let TabContent::Preview {
                view,
                show_source,
                md_mode,
                ..
            } = &tab.content
            {
                let visible =
                    i == active && !*show_source && *md_mode != MdMode::Source && overlays_closed;
                apply(view, visible);
            }
            if let TabContent::Browser { view, .. } = &tab.content {
                let visible = i == active && overlays_closed;
                apply(view, visible);
            }
            if let Some(view) = &tab.md_preview {
                let visible = i == active && tab.md_mode != MdMode::Source && overlays_closed;
                apply(view, visible);
            }
        }
    }

    fn subscribe_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// 括号匹配高亮：光标位于括号上或紧邻括号时高亮该括号与匹配括号。
    fn sync_bracket_match(&mut self, cx: &mut Context<Self>) -> bool {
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

    /// 预览页滚动 → 反向同步对应的源编辑器（按滚动比例映射到编辑器内容高度）。
    fn sync_preview_scroll_to_editor(&mut self, cx: &mut Context<Self>) -> bool {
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

    fn apply_lsp_diagnostics(&mut self, cx: &mut Context<Self>) {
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

    /// 快速打开候选项：远端会话时按远端文件过滤，否则按本地工作区。
    fn quick_open_items(&self, query: &str) -> Vec<QuickOpenItem> {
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

    fn open_overlay(&mut self, mode: OverlayMode, window: &mut Window, cx: &mut Context<Self>) {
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

    fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = OverlayMode::None;
        self.sync_preview_visibility(cx);
        self.overlay_query.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.focus_editor(window, cx);
        cx.notify();
    }

    fn focus_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn overlay_changed(&mut self, cx: &mut Context<Self>) {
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

    fn execute_overlay(&mut self, cx: &mut Context<Self>) {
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
            if let Some(view) = &tab.md_preview {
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

    /// 主动操作的即时反馈：只弹浮动提示，不写入通知历史。
    fn show_toast(&mut self, message: impl Into<String>) {
        let (title, message) = split_notification(&message.into());
        self.toast = Some(ToastState {
            title,
            message,
            expanded: false,
            expires_at: std::time::Instant::now() + Duration::from_millis(3200),
        });
    }

    /// Git 等错误反馈：弹浮动错误提示并写入通知历史，避免在侧栏下方常驻报错文本。
    fn show_error_notification(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.push_notification(&message, true);
    }

    /// 后台事件通知：写入通知历史（如远端连接、后台检查结果）。
    fn show_background_notification(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.push_notification(&message, false);
    }

    fn push_notification(&mut self, message: &str, toast: bool) {
        let (title, body) = split_notification(message);
        if toast {
            self.toast = Some(ToastState {
                title: title.clone(),
                message: body.clone(),
                expanded: false,
                expires_at: std::time::Instant::now() + Duration::from_millis(3200),
            });
        }
        self.notification_seq += 1;
        self.notifications.insert(
            0,
            NotificationEntry {
                id: self.notification_seq,
                title,
                text: body,
                time: local_time_hm(),
                expanded: false,
            },
        );
        self.notifications.truncate(30);
    }

    /// 自动关闭到期的浮动通知，返回是否有变化。展开查看详情时不自动关闭。
    fn expire_toast(&mut self) -> bool {
        if let Some(toast) = &self.toast
            && !toast.expanded
            && std::time::Instant::now() >= toast.expires_at
        {
            self.toast = None;
            return true;
        }
        false
    }
}

/// 通知内容拆分：优先按第一个冒号分为「标题 / 内容」，否则首行作为标题，无多行时标题为「提示」。
fn split_notification(text: &str) -> (String, String) {
    if let Some(index) = text.find(['：', ':'])
        && index > 0
        && index <= 32
        && let Some(delimiter) = text[index..].chars().next()
    {
        let title = text[..index].trim().to_owned();
        let body = text[index + delimiter.len_utf8()..].trim_start().to_owned();
        if !title.is_empty() && !body.is_empty() {
            return (title, body);
        }
    }
    if let Some((first, rest)) = text.split_once('\n') {
        let title = first.trim().to_owned();
        let body = rest.trim_start().to_owned();
        if !title.is_empty() && !body.is_empty() {
            return (title, body);
        }
    }
    ("提示".to_owned(), text.to_owned())
}

/// 通知内容是否超过默认展示行数（两行），用于决定是否显示「展开」按钮。
fn notification_is_long(text: &str) -> bool {
    text.lines().count() > 2 || text.chars().count() > 48
}

/// 折叠态通知内容：保留标题外的前两行，超出部分以省略号截断。
fn notification_preview(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() > 2 {
        return format!(
            "{}
{}…",
            lines[0], lines[1]
        );
    }
    if text.chars().count() > 48 {
        let cut: String = text.chars().take(46).collect();
        return format!("{cut}…");
    }
    text.to_owned()
}

/// 把编辑器字号应用到 gpui-component 主题。
fn apply_editor_font(settings: &Settings, cx: &mut App) {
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
fn ui_font_family(settings: &Settings, available: &[String]) -> String {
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
fn ui_font_family_from_app(settings: &Settings, cx: &App) -> String {
    static CACHE: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let available = CACHE.get_or_init(|| detect_ui_fonts(cx));
    ui_font_family(settings, available)
}

/// 界面字体：SystemUIFont 或设置值，并带 CJK 回退链。
fn ui_font(family: &str) -> gpui::Font {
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
fn editor_font(family: impl Into<SharedString>) -> gpui::Font {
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
fn editor_element(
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
fn editor_font_family_from_app(settings: &Settings, cx: &App) -> String {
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
fn editor_font_family(settings: &Settings, available: &[String], default_family: &str) -> String {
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
fn type_font_override<'a>(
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
    // ---- 知识库 ----

    fn open_knowledge_shelf(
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

    fn open_knowledge_note(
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
    fn edit_knowledge_note(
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

    fn prompt_knowledge_new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn prompt_knowledge_rename_note(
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

    fn delete_knowledge_note(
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
    fn backup_knowledge_dialog(&mut self, cx: &mut Context<Self>) {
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

    fn render_knowledge_panel(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p(px(12.))
            .gap(px(8.))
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
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .bg(p.surface)
                        .hover(move |style| style.bg(p.surface3))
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
                        .rounded(px(8.))
                        .bg(p.surface2)
                        .cursor_pointer()
                        .hover(move |style| style.bg(p.surface3))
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
                        .rounded(px(8.))
                        .bg(p.surface2)
                        .cursor_pointer()
                        .hover(move |style| style.bg(p.surface3))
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
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_color(p.accent_text)
                            .hover(move |style| style.bg(p.surface3))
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
                    .rounded(px(6.))
                    .bg(p.surface2)
                    .text_size(ui_px(11.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.surface3))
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
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(move |style| style.bg(p.surface3))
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
                        .rounded(px(6.))
                        .cursor_pointer()
                        .when(selected, |this| this.bg(p.surface3).text_color(p.fg))
                        .hover(move |style| style.bg(p.surface3))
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
                            .rounded(px(6.))
                            .text_size(ui_px(11.))
                            .cursor_pointer()
                            .bg(if active { p.surface3 } else { p.surface2 })
                            .text_color(if active { p.fg } else { p.fg2 })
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
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_color(p.accent_text)
                            .hover(move |style| style.bg(p.surface3))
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
    fn sync_preview_wikilinks(&mut self, cx: &mut Context<Self>) -> bool {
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
    fn sync_preview_external_links(&mut self, cx: &mut Context<Self>) -> bool {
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
    fn open_browser_tab(&mut self, url: String, cx: &mut Context<Self>) {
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

    // ---- 远端连接 ----

    fn open_connect_form(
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

    fn set_connect_form(&mut self, form: ConnectForm, window: &mut Window, cx: &mut Context<Self>) {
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

    fn read_connect_form(&self, cx: &Context<Self>) -> ConnectForm {
        let mut form = self.remote.form.clone().unwrap_or_default();
        form.name = self.remote_name_input.read(cx).value().to_string();
        form.group = self.remote_group_input.read(cx).value().to_string();
        form.host = self.remote_host_input.read(cx).value().to_string();
        form.port = self.remote_port_input.read(cx).value().to_string();
        form.identity = self.remote_identity_input.read(cx).value().to_string();
        form.path = self.remote_path_input.read(cx).value().to_string();
        form
    }

    fn submit_connect_form(&mut self, cx: &mut Context<Self>) {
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

    fn connect_remote(&mut self, connection: RemoteConnection, cx: &mut Context<Self>) {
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
    fn start_remote_events(&mut self, cx: &mut Context<Self>) {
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

    fn disconnect_remote(&mut self, cx: &mut Context<Self>) {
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

    fn shutdown_remote_lsp(&mut self) {
        for (_, client) in self.remote_lsp.drain() {
            client.stop();
        }
        self.remote_lsp_ready.clear();
        self.remote_docs.clear();
        self.remote_diagnostics.clear();
    }

    fn toggle_remote_dir(&mut self, relative: String, cx: &mut Context<Self>) {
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

    fn reload_remote_tree(&mut self, cx: &mut Context<Self>) {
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

    fn remote_uri_for_target(&self, target: &RemoteTarget) -> String {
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

    fn open_remote_file(&mut self, relative: String, cx: &mut Context<Self>) {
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

    fn open_remote_file_at(&mut self, relative: String, line: usize, cx: &mut Context<Self>) {
        self.pending_remote_line = Some((relative.clone(), line));
        self.open_remote_file(relative, cx);
    }

    fn ensure_remote_lsp(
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

    fn poll_remote_lsp(&mut self, cx: &mut Context<Self>) -> bool {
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

    fn create_remote_editor(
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
                .folding(true)
                .line_number(true)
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

    fn open_remote_terminal(&mut self, cx: &mut Context<Self>) {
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

    fn push_terminal_view(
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

    // ---- 远端 Git ----

    fn remote_git_params(root: &str, extra: serde_json::Value) -> serde_json::Value {
        let mut value = serde_json::json!({ "root": root });
        if let (Some(map), Some(extra)) = (value.as_object_mut(), extra.as_object()) {
            for (key, item) in extra {
                map.insert(key.clone(), item.clone());
            }
        }
        value
    }

    fn call_remote_git(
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

    fn refresh_remote_git(&mut self, cx: &mut Context<Self>) {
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

    fn refresh_remote_diff(&mut self, cx: &mut Context<Self>) {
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

    fn render_remote_files_panel(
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
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(p.fg2)
                .hover(move |style| style.bg(p.surface3))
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

    // ---- 远端面板 ----

    fn render_remote_panel(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p(px(12.))
            .gap(px(8.))
            .text_size(ui_px(12.));

        if let Some(error) = self.remote.error.clone() {
            body = body.child(
                div()
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(8.))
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
                    .gap(px(6.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_color(p.fg2)
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(move |style| style.bg(p.surface3))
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
                    .child(Icon::new(IconName::Folder).with_size(px(13.)))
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
                        .rounded(px(8.))
                        .cursor_pointer()
                        .bg(if connected { p.surface3 } else { p.surface })
                        .text_color(p.fg)
                        .hover(move |style| style.bg(p.surface3))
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
                .rounded(px(8.))
                .bg(p.surface2)
                .cursor_pointer()
                .hover(move |style| style.bg(p.surface3))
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
                                    .rounded(px(6.))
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
                                    .rounded(px(6.))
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
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(move |style| style.bg(p.surface3))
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
                    .rounded(px(10.))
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

    fn render_connect_dialog(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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
                .rounded(px(8.))
                .text_size(ui_px(12.))
                .cursor_pointer()
                .bg(if active { p.surface3 } else { p.surface2 })
                .text_color(if active { p.fg } else { p.fg2 })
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
            .p(px(18.))
            .rounded(px(16.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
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
                        .rounded(px(8.))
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
                        .rounded(px(8.))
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
            .bg(gpui::rgba(0x00000080))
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

    fn open_file_with(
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
                .folding(true)
                .line_number(true)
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

    fn save_active(&mut self, cx: &mut Context<Self>) {
        self.save_tab(self.active_tab, cx);
    }

    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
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

    fn force_close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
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

    fn save_tab(&mut self, index: usize, cx: &mut Context<Self>) {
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

    fn switch_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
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
    fn close_other_tabs(&mut self, keep: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut index = self.tabs.len();
        while index > 0 {
            index -= 1;
            if index != keep {
                self.close_tab(index, window, cx);
            }
        }
    }

    /// 关闭指定下标右侧的全部标签。
    fn close_tabs_right(&mut self, from: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut index = self.tabs.len();
        while index > from + 1 {
            index -= 1;
            self.close_tab(index, window, cx);
        }
    }

    /// 关闭全部标签。
    fn close_all_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut index = self.tabs.len();
        while index > 0 {
            index -= 1;
            self.close_tab(index, window, cx);
        }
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

    // ---- 终端 ----

    fn new_terminal_session(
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
    fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// 打开（或激活）设置标签并定位到指定分类。
    fn open_settings_at(&mut self, category: usize, cx: &mut Context<Self>) {
        self.open_settings_tab(cx);
        self.settings_category = category;
        self.settings_scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    fn open_settings_tab(&mut self, cx: &mut Context<Self>) {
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

    fn refresh_git(&mut self, cx: &mut Context<Self>) {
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

    fn refresh_selected_diff(&mut self, root: &Path) {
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
    fn sync_git_diff_model(&mut self, diff: Option<&openstark_git::FileDiff>) {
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
    fn rebuild_git_diff_view(&mut self) {
        self.git_diff_view = Rc::new(match &self.git_diff_model {
            Some(model) => model.view(&self.git.diff_expanded, self.git.diff_expand_all),
            None => crate::git_diff::GitDiffView::default(),
        });
    }

    fn select_git_file(&mut self, file: String, cx: &mut Context<Self>) {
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
    fn refresh_commit_suggestions(&mut self, cx: &Context<Self>) {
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
    fn apply_commit_suggestion(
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

    fn git_commit_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    fn git_cli_action(&mut self, args: &[&str], cx: &mut Context<Self>) {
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
    fn git_merge_branch_action(&mut self, name: String, cx: &mut Context<Self>) {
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

    // ---- 搜索 ----

    /// 取消进行中的搜索（本地取消标记 / 远端 search_cancel 请求）。
    fn cancel_search(&mut self, cx: &mut Context<Self>) {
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

    fn search_globs(&self, cx: &App) -> (Vec<String>, Vec<String>) {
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

    fn run_search(&mut self, cx: &mut Context<Self>) {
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
    fn start_search_spinner(&mut self, cx: &mut Context<Self>) {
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
    fn request_replace_all(&mut self, cx: &mut Context<Self>) {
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

    fn confirm_dialog_close(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        self.confirm_choice = false;
        cx.notify();
    }

    fn confirm_dialog_accept(&mut self, cx: &mut Context<Self>) {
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
        }
        cx.notify();
    }

    fn run_replace_all(&mut self, cx: &mut Context<Self>) {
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

    fn jump_to_location(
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
    fn active_editor_entity(&self) -> Option<Entity<EditorState>> {
        match &self.tabs.get(self.active_tab)?.content {
            TabContent::Editor { state, .. } => Some(state.clone()),
            TabContent::SplitEditor { left, .. } => Some(left.clone()),
            _ => None,
        }
    }

    /// 打开（或聚焦）编辑器查找条；`replace_mode` 为 true 时同时展开替换行。
    fn open_find_bar(&mut self, replace_mode: bool, window: &mut Window, cx: &mut Context<Self>) {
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
    fn apply_find_to(&mut self, editor: Entity<EditorState>, cx: &mut Context<Self>) {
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
    fn apply_find(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.find.target.clone() {
            self.apply_find_to(editor, cx);
        }
    }

    /// 跳到下一个（`step > 0`）或上一个匹配项。
    fn find_step(&mut self, step: i32, cx: &mut Context<Self>) {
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
    fn find_replace_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    fn find_replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    fn close_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    fn sync_find_bar(&mut self, cx: &mut Context<Self>) {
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

    /// 当前活动编辑器标签的（状态、语言、路径、光标字节偏移、远端来源）。
    fn active_editor(&self, cx: &Context<Self>) -> Option<ActiveEditor> {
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
    fn active_lsp_endpoint(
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

    /// 内存详细查看器：列出占用最高的进程。
    fn render_memory_panel(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .rounded(px(6.))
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
            .rounded(px(12.))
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
                            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.memory_panel_open = false;
                                cx.notify();
                            }))
                            .child(Icon::new(IconName::X).with_size(px(11.))),
                    ),
            )
            .child(list)
    }

    /// 状态栏下拉触发器：`kind` 为 0 缩进 / 1 字符集 / 2 换行符。
    fn render_status_dropdown_trigger(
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
            .gap(px(3.))
            .rounded(px(4.))
            .px(px(3.))
            .cursor_pointer()
            .text_color(if open { p.fg } else { p.fg2 })
            .when(open, |this| this.bg(p.surface3))
            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
    fn render_status_dropdown(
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
            .rounded(px(10.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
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
                    .rounded(px(6.))
                    .text_size(ui_px(12.))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_color(if selected { p.fg } else { p.fg2 })
                    .when(selected, |this| this.bg(p.surface3))
                    .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
    fn apply_status_choice(&mut self, kind: u8, value: &str) {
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

    /// 生效的缩进宽度：工作区配置优先，否则全局默认。
    fn effective_tab_size(&self) -> usize {
        let config_tab = self.workspace.config().tab_size;
        if config_tab > 0 {
            config_tab.clamp(1, 8)
        } else {
            self.settings.editor.tab_size
        }
    }

    /// 生效的 LSP 覆盖：工作区非空项优先，其余沿用全局。
    fn effective_lsp(&self) -> crate::settings::LspSettings {
        self.workspace.config().merged_lsp(&self.settings.lsp)
    }

    /// 生效的终端 shell：工作区配置优先，否则全局。
    fn effective_terminal_shell(&self) -> String {
        let config_shell = self.workspace.config().terminal_shell.trim();
        if config_shell.is_empty() {
            self.settings.terminal.shell.trim().to_owned()
        } else {
            config_shell.to_owned()
        }
    }

    /// 新建文件 / 打开未知编码文件时的默认字符集与换行符（工作区配置优先）。
    fn default_file_encoding(&self) -> (String, String) {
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
    fn encoding_hint_for(&self, path: &Path) -> String {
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
    fn remember_encoding_for(&mut self, path: &Path, encoding: &str) {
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
    fn notify_lsp_missing(&mut self, language: LanguageKind) {
        if self.lsp_missing_notified.contains(&language) {
            return;
        }
        self.lsp_missing_notified.push(language);
        self.show_toast("未检测到该语言的语言服务器");
    }

    /// 查找引用：请求 LSP `textDocument/references` 并以弹出列表展示。
    fn lsp_find_references(&mut self, cx: &mut Context<Self>) {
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
    fn lsp_format_document(&mut self, cx: &mut Context<Self>) {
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
    fn lsp_start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn perform_rename(&mut self, new_name: String, cx: &mut Context<Self>) {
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
        match panel {
            Panel::Git => self.refresh_git(cx),
            Panel::Knowledge => self.knowledge.reload(),
            Panel::Outline => self.refresh_outline(cx),
            Panel::Tasks => self.refresh_tasks(),
            _ => {}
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

    fn apply_editor_settings_to_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

// ---- 渲染 ----

const ACTIVITY_WIDTH: f32 = 52.;

/// 设置页分类与二级子分类（标签, 图标, 子分类）。
const SETTINGS_CATEGORIES: [(&str, IconName, &[&str]); 9] = [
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
const SETTINGS_UPDATES: usize = 6;
/// 「最近工作区」分类下标。
const SETTINGS_RECENT: usize = 7;
/// 「关于」分类下标（菜单「关于」跳转目标）。
const SETTINGS_ABOUT: usize = 8;
const TABBAR_HEIGHT: f32 = 44.;

/// 界面字号基准（百分之一像素），由设置里的「界面字号」更新。
static UI_FONT_SIZE_CENTI: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1300);

/// 按界面基准字号换算界面字号：以 13px 为基准做等量偏移，保持原有层级关系。
fn ui_px(design_px: f32) -> gpui::Pixels {
    let base = UI_FONT_SIZE_CENTI.load(std::sync::atomic::Ordering::Relaxed) as f32 / 100.;
    px(design_px + (base - 13.).clamp(-2., 3.))
}

/// 标签标题的最大宽度（超出省略）。
const TAB_MAX_TITLE_WIDTH: f32 = 200.;

/// 标签内除标题以外的固定宽度：左 10 / 右 4 内边距 + 间距 2 + 关闭按钮 20。
const TAB_CHROME_WIDTH: f32 = 10. + 4. + 2. + 20.;

/// 按界面字体实测单行文本宽度（px）。
fn measure_ui_text(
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
fn fit_tab_title(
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
fn tab_occupancy(window: &mut Window, title: &str, dirty: bool, font_size: gpui::Pixels) -> f32 {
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
enum FontDropdown {
    /// 编辑器字体（等宽）。
    Editor,
    /// 界面字体（无衬线）。
    Ui,
}

/// 常见等宽字体家族名（用于从本机字体里筛出候选并与首选顺序对齐）。
const KNOWN_MONO_FAMILIES: [&str; 8] = [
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
const DEFAULT_MONO_FALLBACKS: [&str; 3] = ["JetBrains Mono", "Cascadia Mono", "Consolas"];

/// 探测本机已安装的等宽字体：按 `KNOWN_MONO_FAMILIES` 的首选顺序排列，
/// 其余含 Mono/Code 的家族追加在后。所有名字都保证本机可解析。
fn detect_mono_fonts(cx: &App) -> Vec<String> {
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
const KNOWN_UI_FAMILIES: [&str; 7] = [
    "Segoe UI Variable Text",
    "Segoe UI",
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "PingFang SC",
    "Arial",
    "Tahoma",
];

/// 探测本机已安装的界面字体候选（保留顺序）。
fn detect_ui_fonts(cx: &App) -> Vec<String> {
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
fn default_mono_font(cx: &App) -> String {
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
    tool_button_with_tip(id, icon, "", p, on_click)
}

/// 带中文悬停提示的工具按钮（`tip` 为空时不显示提示）。
fn tool_button_with_tip(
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

impl AppShell {
    fn render_activity(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = self.dark;
        let logo = div()
            .id("focus-enter")
            .flex()
            .items_center()
            .justify_center()
            .size(px(32.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(move |style| style.opacity(0.85))
            .on_click(cx.listener(|this, _, window, cx| {
                this.focus_mode = true;
                this.focus_handle.focus(window, cx);
                cx.notify();
            }))
            .tooltip(|window, cx| Tooltip::new("进入专注模式").build(window, cx))
            .child(gpui::img(app_icon_image(dark)).size(px(32.)));

        let mut column = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .w(px(ACTIVITY_WIDTH))
            .h_full()
            .p(px(10.))
            .bg(p.side_bg)
            .border_r_1()
            .border_color(p.border)
            .flex_shrink_0()
            .child(logo)
            .child(
                // 分隔符：加粗，上下留白与图标边距一致，整块区域可拖动窗口
                div()
                    .w(px(ACTIVITY_WIDTH))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .py(px(8.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(div().w(px(20.)).h(px(2.)).rounded_full().bg(p.border)),
            );

        for (index, panel) in Panel::ALL.into_iter().enumerate() {
            let active = self.panel == panel && self.side_open;
            column = column.child(
                div()
                    .id(("act", index))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(32.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(if active { p.fg } else { p.fg2 })
                    .when(active, |this| this.bg(p.surface3))
                    .hover(move |style| style.bg(p.surface3).text_color(p.fg))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.notifications_open = false;
                        this.handle_toggle_panel(panel, window, cx)
                    }))
                    .tooltip(move |window, cx| Tooltip::new(panel.title()).build(window, cx))
                    .child(Icon::new(panel.icon()).with_size(px(24.))),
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
                .size(px(32.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(if terminal_active { p.fg } else { p.fg2 })
                .when(terminal_active, |this| this.bg(p.surface3))
                .hover(move |style| style.bg(p.surface3).text_color(p.fg))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.notifications_open = false;
                    this.open_terminal(window, cx)
                }))
                .tooltip(|window, cx| Tooltip::new("终端").build(window, cx))
                .child(Icon::new(IconName::SquareTerminal).with_size(px(24.))),
        );

        column = column.child(div().flex_1());

        // 通知中心：显示未读数量徽标
        let notification_count = self.notifications.len();
        column = column.child(
            div()
                .id("act-notifications")
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .size(px(32.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(if self.notifications_open { p.fg } else { p.fg2 })
                .when(self.notifications_open, |this| this.bg(p.surface3))
                .hover(move |style| style.bg(p.surface3).text_color(p.fg))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.notifications_open = !this.notifications_open;
                    this.menu_open = false;
                    this.sync_preview_visibility(cx);
                    cx.notify();
                }))
                .tooltip(|window, cx| Tooltip::new("通知").build(window, cx))
                .child(Icon::new(IconName::Bell).with_size(px(24.)))
                .when(notification_count > 0, |this| {
                    this.child(
                        div()
                            .absolute()
                            .top(px(0.))
                            .right(px(0.))
                            .min_w(px(16.))
                            .h(px(16.))
                            .px(px(3.))
                            .rounded(px(8.))
                            .bg(p.danger)
                            .text_color(p.bg)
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
                .size(px(32.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(p.fg2)
                .hover(move |style| style.bg(p.surface3).text_color(p.fg))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.notifications_open = false;
                    this.open_overlay(OverlayMode::Command, window, cx)
                }))
                .tooltip(|window, cx| Tooltip::new("命令面板").build(window, cx))
                .child(Icon::new(IconName::Command).with_size(px(24.))),
        );
        // 菜单与设置
        column = column.child(
            div()
                .id("act-settings")
                .flex()
                .items_center()
                .justify_center()
                .size(px(32.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(if self.menu_open { p.fg } else { p.fg2 })
                .when(self.menu_open, |this| this.bg(p.surface3))
                .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
                .child(Icon::new(IconName::Settings).with_size(px(24.))),
        );

        column
    }

    fn render_notifications_popover(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (width, height) = self.notif_size;
        let mut list = div()
            .id("notifications-list")
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(6.))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        if self.notifications.is_empty() {
            list = list.child(
                div()
                    .py(px(24.))
                    .text_center()
                    .text_size(ui_px(12.))
                    .text_color(p.fg_muted)
                    .child("暂无通知"),
            );
        }
        for entry in &self.notifications {
            let id = entry.id;
            let expanded = entry.expanded;
            let long = notification_is_long(&entry.text);
            let mut body = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .flex_1()
                .min_w(px(0.))
                .child(
                    div()
                        .text_size(ui_px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg)
                        .child(entry.title.clone()),
                )
                .child(
                    div()
                        .text_size(ui_px(12.))
                        .text_color(p.fg2)
                        .child(if expanded {
                            entry.text.clone()
                        } else {
                            notification_preview(&entry.text)
                        }),
                );
            if long {
                body = body.child(
                    div()
                        .id(("notification-toggle", id as usize))
                        .self_start()
                        .text_size(ui_px(11.))
                        .text_color(p.accent_text)
                        .cursor_pointer()
                        .hover(move |style| style.text_color(p.accent))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(item) = this.notifications.iter_mut().find(|e| e.id == id) {
                                item.expanded = !item.expanded;
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }))
                        .child(if expanded { "收起" } else { "展开" }),
                );
            }
            body = body.child(
                div()
                    .text_size(ui_px(11.))
                    .text_color(p.fg_muted)
                    .child(entry.time.clone()),
            );
            list = list.child(
                div()
                    .id(("notification-item", id as usize))
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .hover(move |style| style.bg(p.surface3))
                    .child(body)
                    .child(
                        div()
                            .id(("notification-delete", id as usize))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(20.))
                            .rounded_full()
                            .cursor_pointer()
                            .text_color(p.fg_muted)
                            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.notifications.retain(|entry| entry.id != id);
                                cx.notify();
                            }))
                            .child(Icon::new(IconName::X).with_size(px(11.))),
                    ),
            );
        }
        div()
            .id("notifications-popover")
            .absolute()
            .left(px(ACTIVITY_WIDTH + 4.))
            .bottom(px(44.))
            .w(px(width))
            .h(px(height))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .rounded(px(16.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .justify_between()
                            .px(px(12.))
                            .py(px(10.))
                            .border_b_1()
                            .border_color(p.border)
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("通知"))
                            .child(
                                div()
                                    .id("notifications-clear")
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded(px(6.))
                                    .text_size(ui_px(12.))
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(move |style| style.bg(p.surface3))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.notifications.clear();
                                        cx.notify();
                                    }))
                                    .child("清空全部"),
                            ),
                    )
                    .child(list)
                    // 右边缘：拖动改宽
                    .child(
                        div()
                            .id("notif-resize-right")
                            .absolute()
                            .top(px(12.))
                            .bottom(px(12.))
                            .right(px(0.))
                            .w(px(6.))
                            .cursor_col_resize()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                    this.notif_resize_origin = Some((
                                        f32::from(event.position.x),
                                        f32::from(event.position.y),
                                        this.notif_size.0,
                                        this.notif_size.1,
                                        0,
                                    ));
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            )
                            .on_drag(NotifResize, |_, _, _, cx| cx.new(|_| NotifResizePreview)),
                    )
                    // 上边缘：向上拖动改高
                    .child(
                        div()
                            .id("notif-resize-top")
                            .absolute()
                            .top(px(0.))
                            .left(px(12.))
                            .right(px(12.))
                            .h(px(6.))
                            .cursor_row_resize()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                    this.notif_resize_origin = Some((
                                        f32::from(event.position.x),
                                        f32::from(event.position.y),
                                        this.notif_size.0,
                                        this.notif_size.1,
                                        1,
                                    ));
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            )
                            .on_drag(NotifResize, |_, _, _, cx| cx.new(|_| NotifResizePreview)),
                    )
                    // 右上角：宽高同时调整
                    .child(
                        div()
                            .id("notif-resize-corner")
                            .absolute()
                            .top(px(0.))
                            .right(px(0.))
                            .size(px(12.))
                            .cursor_nwse_resize()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                    this.notif_resize_origin = Some((
                                        f32::from(event.position.x),
                                        f32::from(event.position.y),
                                        this.notif_size.0,
                                        this.notif_size.1,
                                        2,
                                    ));
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            )
                            .on_drag(NotifResize, |_, _, _, cx| cx.new(|_| NotifResizePreview)),
                    ),
            )
    }

    fn render_context_menu(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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
        let estimated_height = 12. + items.len() as f32 * 29.;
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
            .p(px(6.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .gap(px(1.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(items)
            .into_any_element()
    }

    fn context_menu_item(
        &self,
        id: &'static str,
        label: &'static str,
        p: Palette,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> gpui::AnyElement {
        div()
            .id(id)
            .px(px(10.))
            .py(px(6.))
            .rounded(px(6.))
            .text_size(ui_px(12.))
            .text_color(p.fg)
            .cursor_pointer()
            .hover(move |style| style.bg(p.surface3))
            .on_click(on_click)
            .child(label)
            .into_any_element()
    }

    /// 切换工作区确认框：说明目标工作区与影响，提供「取消 / 在新窗口打开 / 在此窗口打开」。
    fn render_workspace_switch_dialog(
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
                .rounded(px(8.))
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
                    .rounded(px(8.))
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
                .rounded(px(8.))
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
            .bg(gpui::rgba(0x00000080))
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
                    .p(px(16.))
                    .rounded(px(16.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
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
    fn context_menu_item_disabled(
        &self,
        id: &'static str,
        label: &'static str,
        p: Palette,
    ) -> gpui::AnyElement {
        div()
            .id(id)
            .px(px(10.))
            .py(px(6.))
            .rounded(px(6.))
            .text_size(ui_px(12.))
            .text_color(p.fg_muted)
            .child(label)
            .into_any_element()
    }

    /// 把剪贴板里的文件列表粘贴到 `dest`：复制逐项拷贝，剪切拷贝后删除源；
    /// 遇到同名目标或拷贝失败即停止并提示，剪切全部成功后清空剪贴板。
    fn paste_into(&mut self, dest: &std::path::Path) {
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

    fn render_menu_popover(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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
        for (label, _actions) in groups {
            let open = self.menu_sub == Some(label);
            panel = panel.child(
                div()
                    .id(SharedString::from(format!("menu-{label}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .text_color(p.fg)
                    .cursor_pointer()
                    .when(open, |this| this.bg(p.surface3))
                    .hover(move |style| style.bg(p.surface3))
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
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .text_color(p.fg)
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.surface3))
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
    fn render_menu_sub(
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
            .w(px(232.))
            .max_h(px(420.))
            .p(px(6.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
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
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .text_color(p.fg2)
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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

    fn render_sidebar(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut header = h_flex()
            .id("sidebar-drag-header")
            .h(px(48.))
            .px(px(16.))
            .justify_between()
            .text_color(p.fg)
            .text_size(ui_px(15.))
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
            Panel::Knowledge => {
                header = header.child(tool_button(
                    "kb-new-note-header",
                    IconName::Plus,
                    p,
                    cx.listener(|this, _, window, cx| this.prompt_knowledge_new_note(window, cx)),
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
            .bg(p.side_bg)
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
    fn render_sidebar_resizer(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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

    fn render_files_panel(&mut self, p: Palette, cx: &mut Context<Self>) -> gpui::AnyElement {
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
        let active_path = self
            .tabs
            .get(self.active_tab)
            .and_then(|tab| tab.path.clone());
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
            .overflow_hidden();

        // 工作区根行 + 操作按钮
        let mut root_row = h_flex()
            .px(px(12.))
            .py(px(6.))
            .gap(px(6.))
            .items_center()
            .text_color(p.fg)
            .text_size(ui_px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().flex_1().child(root_name));
        root_row = root_row
            .child(tool_button_with_tip(
                "files-reveal",
                IconName::Crosshair,
                "定位当前打开文件在文件树中的位置",
                p,
                cx.listener(|this, _, _, cx| this.reveal_active_file(cx)),
            ))
            .child(tool_button_with_tip(
                "files-new-file",
                IconName::FilePlus,
                "新建文件",
                p,
                cx.listener(|this, _, window, cx| this.prompt_new_file(window, cx)),
            ))
            .child(tool_button_with_tip(
                "files-new-folder",
                IconName::FolderPlus,
                "新建文件夹",
                p,
                cx.listener(|this, _, window, cx| this.prompt_new_folder(window, cx)),
            ))
            .child(tool_button_with_tip(
                "files-collapse",
                IconName::ListCollapse,
                "折叠全部文件夹",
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
                "刷新文件树",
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
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .scrollbar_width(px(0.))
            .pr(px(8.))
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
            let opened = active_path.as_deref() == Some(path.as_path());
            let full_name = row.name.clone();
            let show_tooltip = self.context_menu.is_none();
            let mut row_el = h_flex()
                .id(("tree-row", index))
                .pl(px(8. + depth as f32 * indent))
                .pr(px(6.))
                .h(px(row_height))
                .min_h(px(row_height))
                .max_h(px(row_height))
                .flex_shrink_0()
                .gap(px(4.))
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(p.fg2)
                .when(selected, |this| this.bg(p.surface3))
                .when(opened && !selected, |this| this.bg(p.surface2))
                .hover(move |style| style.bg(p.surface3))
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
                        .text_size(ui_px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(git_status_color(letter, p))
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
    fn active_file_info(&self, cx: &Context<Self>) -> String {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return String::new();
        };
        let state = match &tab.content {
            TabContent::Editor { state, .. } => Some(state.clone()),
            TabContent::SplitEditor { left, .. } => Some(left.clone()),
            _ => None,
        };
        let Some(state) = state else {
            return String::new();
        };
        let text = state.read(cx).text().to_string();
        let lines = text.lines().count().max(1);
        let chars = text.chars().filter(|ch| !ch.is_whitespace()).count();
        let bytes = tab
            .path
            .as_ref()
            .and_then(|path| std::fs::metadata(path).ok())
            .map(|meta| meta.len())
            .unwrap_or(text.len() as u64);
        format!(
            "{} · {} 行 · {} 字",
            human_size(bytes),
            lines,
            format_count(chars)
        )
    }

    /// 应用内下载安装包到 `data/cache/updates`，完成后在设置页保留结果与打开入口。
    fn download_upgrade(&mut self, url: String, cx: &mut Context<Self>) {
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

    /// 定位当前打开文件：展开其父目录链并选中、滚动到对应行。
    fn reveal_active_file(&mut self, cx: &mut Context<Self>) {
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

    fn search_hit_open(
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
    fn render_find_bar(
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
            .when(case, |el| el.bg(p.tint))
            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
            .when(word, |el| el.bg(p.tint))
            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(if replace_open {
                p.accent_text
            } else {
                p.fg_muted
            })
            .when(replace_open, |el| el.bg(p.tint))
            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
            .rounded(px(6.))
            .when(has_match, |el| el.cursor_pointer())
            .when(!has_match, |el| el.opacity(0.45))
            .text_color(p.fg_muted)
            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
            .rounded(px(6.))
            .when(has_match, |el| el.cursor_pointer())
            .when(!has_match, |el| el.opacity(0.45))
            .text_color(p.fg_muted)
            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(p.fg_muted)
            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
            .tooltip(|window, cx| Tooltip::new("关闭查找 (Esc)").build(window, cx))
            .on_click(cx.listener(|this, _, window, cx| this.close_find_bar(window, cx)))
            .child(Icon::new(IconName::Close).with_size(px(14.)));

        let query_input = div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .gap(px(2.))
            .h(px(28.))
            .pl(px(8.))
            .pr(px(4.))
            .rounded(px(7.))
            .border_1()
            .border_color(p.fg_muted.opacity(0.55))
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
            .gap(px(6.))
            .px(px(12.))
            .py(px(8.))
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
                            .h(px(28.))
                            .px(px(8.))
                            .rounded(px(7.))
                            .border_1()
                            .border_color(p.fg_muted.opacity(0.55))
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
                            .rounded(px(6.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface2)
                            .text_size(ui_px(11.))
                            .text_color(p.fg2)
                            .when(has_match, |el| el.cursor_pointer())
                            .when(!has_match, |el| el.opacity(0.45))
                            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
                            .rounded(px(6.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface2)
                            .text_size(ui_px(11.))
                            .text_color(p.fg2)
                            .when(has_match, |el| el.cursor_pointer())
                            .when(!has_match, |el| el.opacity(0.45))
                            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
    fn search_field(&self, input: &Entity<InputState>, p: Palette) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .w_full()
            .h(px(32.))
            .px(px(2.))
            .rounded(px(8.))
            .bg(p.surface)
            .border_1()
            .border_color(p.fg_muted.opacity(0.55))
            // 左右内边距由内部输入框控制，外层容器不再额外留白
            .child(Input::new(input).appearance(false).w_full().px(px(5.)))
    }

    /// 搜索选项开关（Aa 区分大小写 / ab 全词匹配 / .* 正则），带悬停气泡。
    fn search_toggle(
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
            .w(px(28.))
            .h(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .cursor_pointer()
            .text_size(ui_px(11.))
            .bg(if active { p.tint } else { p.surface2 })
            .text_color(if active { p.accent_text } else { p.fg2 })
            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
            .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| on_toggle(this, cx)))
            .child(label)
    }

    /// 结果列表上方的小图标按钮（清除 / 树形 / 折叠），带悬停气泡。
    fn search_tool(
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
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(if active { p.accent_text } else { p.fg2 })
            .when(active, |this| this.bg(p.tint))
            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
            .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(Icon::new(icon).with_size(px(14.)))
    }

    /// 面板内的小按钮（搜索 / 取消 / 全部替换）。
    fn search_button(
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
            .rounded(px(6.))
            .cursor_pointer()
            .text_size(ui_px(12.))
            .bg(if primary { p.accent } else { p.surface2 })
            .text_color(if primary { gpui::white() } else { p.fg })
            .hover(move |style| style.bg(if primary { p.accent } else { p.surface3 }))
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(label)
    }

    /// 分组标题右侧的命中数徽标（圆角胶囊）。
    fn search_count_badge(&self, count: usize, p: Palette) -> gpui::Div {
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .min_w(px(18.))
            .h(px(16.))
            .px(px(5.))
            .rounded(px(8.))
            .bg(p.surface2)
            .text_size(ui_px(11.))
            .text_color(p.fg_muted)
            .child(count.to_string())
    }

    /// 单条搜索结果：单行代码，命中字符用查找底色高亮。
    fn search_hit_row(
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
            .pl(px(8. + indent))
            .pr(px(8.))
            .py(px(2.))
            // 树形下作为文件分组的子项：左侧竖线表示层级
            .when(indent > 0., |el| el.border_l_1().border_color(p.border))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(move |style| style.bg(p.surface3))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.search_hit_open(path.clone(), line as usize - 1, window, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .font_family(mono)
                    .text_size(ui_px(12.))
                    .text_color(p.fg2)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(StyledText::new(text).with_highlights(highlights)),
            )
    }

    /// 结果在工作区内的相对路径（远端工作区直接用远端路径）。
    fn search_relative_path(&self, path: &Path) -> String {
        if self.search.remote || self.remote.session.is_some() {
            path.to_string_lossy().replace('\\', "/")
        } else {
            self.workspace
                .root()
                .map(|root| crate::workspace::relative_path(root, path))
                .unwrap_or_else(|| path.display().to_string())
        }
    }

    fn render_search_panel(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p(px(12.))
            .gap(px(8.));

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
                .rounded(px(6.))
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
                .text_size(ui_px(12.))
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
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(ui_px(12.))
                    .text_color(p.fg)
                    .hover(move |style| style.bg(p.surface3))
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
                            .hover(move |style| style.bg(p.surface3))
                            .tooltip(move |window, cx| {
                                Tooltip::new(name_tip.clone()).build(window, cx)
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.search_hit_open(open_path.clone(), 0, window, cx);
                            }))
                            .child(file_type_icon(open_file.as_ref(), p))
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
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(ui_px(12.))
                    .text_color(p.fg)
                    .hover(move |style| style.bg(p.surface3))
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
                    .child(file_type_icon(fname.as_ref(), p))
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
    fn search_results_scrollbar(&self, results: impl IntoElement) -> impl IntoElement {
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

    /// Git 列表滚动容器：悬停侧栏时在面板内边距处显示自定义滚动条，不遮挡行内操作按钮。
    fn git_list_scrollbar(&self, content: impl IntoElement) -> impl IntoElement {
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

    /// 危险操作确认框：标题、说明与「取消 / 确认」。
    fn render_confirm_dialog(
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
                .rounded(px(8.))
                .border_1()
                .border_color(if selected {
                    p.accent.opacity(0.7)
                } else {
                    p.border
                })
                .bg(if selected { p.tint } else { p.surface2 })
                .cursor_pointer()
                .text_size(ui_px(12.))
                .hover(move |style| style.bg(p.surface3))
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
            .bg(gpui::rgba(0x00000080))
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
                    .p(px(16.))
                    .rounded(px(16.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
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
                                    .rounded(px(8.))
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
                                    .rounded(px(8.))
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

    /// 根层分支选择弹框（VS Code 快速选择风格）：搜索 + 动作 + 最近/本地/远程/标签分组。
    fn render_branch_popup(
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
                    .h(px(30.))
                    .px(px(8.))
                    .rounded(px(8.))
                    .bg(p.surface2)
                    .border_1()
                    .border_color(p.fg_muted.opacity(0.55))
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
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_color(p.fg_muted)
                    .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_color(p.fg_muted)
                    .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(ui_px(12.))
                    .text_color(p.fg)
                    .hover(move |style| style.bg(p.tint))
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
                    .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
                        .rounded(px(6.))
                        .hover(move |style| style.bg(p.tint))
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
                                .hover(move |style| {
                                    style.opacity(1.).bg(p.surface3).text_color(p.fg)
                                })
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
                    .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(ui_px(12.))
                            .text_color(p.fg)
                            .hover(move |style| style.bg(p.surface3))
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
                                    .rounded(px(6.))
                                    .hover(move |style| style.bg(p.tint))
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
                                                style.opacity(1.).bg(p.surface3).text_color(p.fg)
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
            .p(px(6.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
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
                    .rounded(px(10.))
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
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(ui_px(12.))
                            .whitespace_nowrap()
                            .when(selected, |this| this.bg(p.tint))
                            .text_color(if danger { p.danger } else { p.fg })
                            .hover(move |style| style.bg(p.tint))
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
    fn branch_popup_action(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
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
    fn branch_submenu_action(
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
    fn delete_branch_action(&mut self, name: String, cx: &mut Context<Self>) {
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

    fn render_git_panel(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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
            .p(px(12.))
            .gap(px(8.));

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
                .gap(px(6.))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(8.))
                .bg(p.surface2)
                .border_1()
                .border_color(p.fg_muted.opacity(0.35))
                .cursor_pointer()
                .text_color(p.fg)
                .hover(move |style| style.bg(p.surface3))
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
                .border_color(if checked {
                    p.accent
                } else {
                    p.fg_muted.opacity(0.35)
                })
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
                .rounded(px(6.))
                .cursor_pointer()
                .hover(move |style| style.bg(p.surface3))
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
                        .rounded(px(8.))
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
            .rounded(px(10.))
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
                .rounded(px(8.))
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
                        .hover(move |style| style.bg(p.surface3))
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
                .rounded(px(10.))
                .border_1()
                .border_color(p.fg_muted.opacity(0.35))
                .bg(p.surface)
                .p(px(8.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .h(px(84.))
                        .w_full()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.surface2)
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
                                .rounded(px(7.))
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

    /// 拖拽重排标签（把 `from` 位置的标签移动到 `to` 位置，保持活动标签不变）。
    fn reorder_tabs(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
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
    fn fit_tab_limit(&mut self, window: &mut Window) -> (usize, bool, f32) {
        let total = f32::from(window.viewport_size().width);
        // 固定占用：首端留白 5 + 竖杠 11 + 窗口按钮组 88（3×24 + 2×8）+ 右边距 20
        let mut reserved = 5. + 11. + 88. + 20.;
        if !self.focus_mode {
            reserved += ACTIVITY_WIDTH;
            if self.side_open {
                reserved += self.sidebar_width;
            }
        }
        // 标签条内边距 3×2 与相邻标签间距 2
        let base_overhead = 6. + 2.;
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

    fn render_tabbar(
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
            .h(px(34.))
            .p(px(3.))
            .rounded(px(8.))
            .bg(p.surface2);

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
            strip = strip.child(
                div()
                    .id(("tab", index))
                    .flex()
                    // 剩余空间够一半时，最后一个可见标签压缩到剩余宽度填满轨道
                    .when(squeeze, |this| this.flex_none().w(px(squeeze_width)))
                    .when(!squeeze, |this| this.flex_none())
                    .items_center()
                    .gap(px(2.))
                    .h(px(28.))
                    .pl(px(10.))
                    .pr(px(4.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(if active { p.fg } else { p.fg2 })
                    .when(active, |this| this.bg(p.surface3))
                    .hover(move |style| style.text_color(p.fg))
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
                        if hovered {
                            this.child(
                                div()
                                    .id(("tab-close", index))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(20.))
                                    .rounded_full()
                                    .cursor_pointer()
                                    .text_color(p.fg_muted)
                                    .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
                            this.child(div().size(px(20.)))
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
                    .rounded(px(8.))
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

        // 首标签左边距 = 标签条上下边距（3px 内边距 + 5px 居中留白）；
        // 末标签到「更多标签」图标 = 该边距的两倍（3 + 10 + 3）。
        h_flex()
            .id("tabbar")
            .relative()
            .w_full()
            .h(px(TABBAR_HEIGHT))
            .flex_shrink_0()
            .pr(px(20.))
            .bg(p.side_bg)
            .border_b_1()
            .border_color(p.border)
            .when_some(left, |this, left| this.child(left))
            .child(
                // 标签栏首端留白：可拖动窗口
                div()
                    .w(px(5.))
                    .h_full()
                    .flex_shrink_0()
                    .window_control_area(WindowControlArea::Drag),
            )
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
                    .gap(px(8.))
                    .flex_shrink_0()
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

    /// 标签溢出下拉按钮（弹层由根容器单独绘制，避免被 WebView2 覆盖）。
    fn render_tab_overflow_button(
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
            .rounded(px(8.))
            .cursor_pointer()
            .occlude()
            .text_color(if open { p.fg } else { p.fg2 })
            .when(open, |this| this.bg(p.surface3))
            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
            .on_click(cx.listener(|this, _, _, cx| {
                this.tab_overflow_open = !this.tab_overflow_open;
                this.sync_preview_visibility(cx);
                cx.notify();
            }))
            .child(Icon::new(IconName::ChevronDown).with_size(px(14.)))
    }

    /// 标签溢出下拉弹层：在根容器层绘制（位于所有内容与预览之上）。
    fn render_tab_overflow_popup(
        &mut self,
        p: Palette,
        visible_limit: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hidden: Vec<(usize, String, bool, bool)> = self
            .tabs
            .iter()
            .enumerate()
            .skip(visible_limit)
            .map(|(index, tab)| (index, tab.title.clone(), tab.dirty, tab.transient))
            .collect();
        let mut menu = div()
            .id("tab-overflow-menu")
            .absolute()
            .top(px(TABBAR_HEIGHT + 2.))
            .right(px(108.))
            .w(px(220.))
            .max_h(px(300.))
            .overflow_y_scroll()
            .p(px(4.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(1.))
            .occlude();
        for (index, title, dirty, transient) in hidden {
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
                    .rounded(px(6.))
                    .text_size(ui_px(12.))
                    .cursor_pointer()
                    .text_color(if active { p.fg } else { p.fg2 })
                    .when(active, |this| this.bg(p.surface3))
                    .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
                                .rounded_full()
                                .cursor_pointer()
                                .text_color(p.fg_muted)
                                .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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

    fn render_settings(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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
            .bg(p.side_bg)
            .border_r_1()
            .border_color(p.border)
            .child(
                div()
                    .px(px(8.))
                    .pb(px(8.))
                    .text_size(ui_px(12.))
                    .text_color(p.fg_muted)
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
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .bg(if active { p.surface3 } else { p.side_bg })
                    .text_color(if active { p.fg } else { p.fg2 })
                    .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
                    .child(Icon::new(icon).with_size(px(16.)))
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
                            .rounded(px(6.))
                            .text_size(ui_px(12.))
                            .cursor_pointer()
                            .text_color(if sub_active { p.fg } else { p.fg_muted })
                            .when(sub_active, |this| this.bg(p.surface3))
                            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
            .p(px(24.))
            .gap(px(16.))
            .bg(p.bg)
            .child(
                div()
                    .max_w(px(760.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(ui_px(20.))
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
                    .rounded(px(8.))
                    .bg(p.surface2);
                for pref in ThemePreference::ALL {
                    let active = settings.appearance.theme == pref;
                    options = options.child(
                        div()
                            .id(SharedString::from(format!("theme-{pref:?}")))
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .text_size(ui_px(12.))
                            .cursor_pointer()
                            .bg(if active { p.surface3 } else { p.surface2 })
                            .text_color(if active { p.fg } else { p.fg2 })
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
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(8.))
                    .bg(p.surface2)
                    .border_1()
                    .border_color(p.border)
                    .text_size(ui_px(12.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.surface3))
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
                            .rounded(px(6.))
                            .text_size(ui_px(12.))
                            .cursor_pointer()
                            .bg(if active { p.surface3 } else { p.surface2 })
                            .text_color(if active { p.fg } else { p.fg2 })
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
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(8.))
                    .bg(p.surface2)
                    .border_1()
                    .border_color(p.border)
                    .text_size(ui_px(12.))
                    .cursor_pointer()
                    .font_family(current_font.clone())
                    .hover(move |style| style.bg(p.surface3))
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
                    "相对字号的倍数，1.55 为默认值",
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
                                .rounded(px(10.))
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
                                .hover(move |style| style.bg(p.surface3))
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
                                        .rounded(px(6.))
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
                            .hover(move |style| style.bg(p.surface3))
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

    fn render_git_commit(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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
    fn render_git_diff_toolbar(&mut self, p: Palette, cx: &mut Context<Self>) -> gpui::AnyElement {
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
                            .hover(move |style| style.bg(p.surface3))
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
                            .hover(move |style| style.bg(p.surface3))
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
                                .hover(move |style| style.bg(p.surface3))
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
                                .hover(move |style| style.bg(p.surface3))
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
                                .hover(move |style| style.bg(p.surface3))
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
                        .hover(move |style| style.bg(p.surface3))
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
                        .rounded(px(6.))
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
                                .hover(move |style| style.bg(p.surface3))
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
                                .hover(move |style| style.bg(p.surface3))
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
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(if self.git.diff_menu_open {
                    p.fg
                } else {
                    p.fg_muted
                })
                .when(self.git.diff_menu_open, |this| this.bg(p.surface3))
                .hover(move |style| style.bg(p.surface3))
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
                    .rounded(px(10.))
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
    fn render_git_diff_pane(&mut self, p: Palette, cx: &mut Context<Self>) -> gpui::AnyElement {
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
    fn git_diff_file_step(&mut self, forward: bool, cx: &mut Context<Self>) {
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
    fn git_diff_step(&mut self, forward: bool, cx: &mut Context<Self>) {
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
    fn toggle_git_diff_fold(&mut self, fold_id: usize, cx: &mut Context<Self>) {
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
    fn render_git_log_view(&mut self, p: Palette, cx: &mut Context<Self>) -> gpui::AnyElement {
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
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(8.))
                    .bg(p.surface2)
                    .text_size(ui_px(12.))
                    .text_color(if self.git.log_query.trim().is_empty() {
                        p.fg_muted
                    } else {
                        p.fg
                    })
                    .cursor_pointer()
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
                        .rounded(px(6.))
                        .bg(p.surface2)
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
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .items_center()
                    .hover(move |style| style.bg(p.surface3))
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
    fn render_blame_column(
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
                    .hover(move |style| style.bg(p.surface3))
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

    fn render_welcome(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut page = div()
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
                    .size(px(64.))
                    .child(gpui::img(app_icon_image(self.dark)).size(px(64.))),
            )
            .child(
                div()
                    .text_size(ui_px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("OpenStark"),
            )
            .child(
                div()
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
                            .cursor_pointer()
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
                .mt(px(10.))
                .w(px(420.))
                .flex()
                .flex_col()
                .gap(px(4.))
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
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .bg(p.surface)
                        .text_size(ui_px(12.))
                        .cursor_pointer()
                        .hover(move |style| style.bg(p.surface3))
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
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .when(selected, |this| this.bg(p.surface3).text_color(p.fg))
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
                            .rounded(px(8.))
                            .cursor_pointer()
                            .when(selected, |this| this.bg(p.surface3).text_color(p.fg))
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

/// Git 侧栏文件夹节点。
#[derive(Default)]
struct GitFolder {
    name: String,
    path: String,
    files: Vec<usize>,
    children: std::collections::BTreeMap<String, GitFolder>,
}

impl GitFolder {
    fn insert(&mut self, parts: &[&str], index: usize) {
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

    fn file_count(&self) -> usize {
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
struct GitTreeMetrics {
    indent: f32,
    row_height: f32,
}

fn git_change_tree_elements(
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
            .rounded(px(6.))
            .cursor_pointer()
            .text_size(ui_px(12.))
            .text_color(p.fg2)
            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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
            .child(
                Icon::new(if collapsed {
                    IconName::Folder
                } else {
                    IconName::FolderOpen
                })
                .with_size(px(14.))
                .text_color(p.accent_text),
            )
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
                    .rounded(px(8.))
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
    let color = match letter {
        'A' => p.success,
        'M' => p.accent_text,
        'D' => p.danger,
        'C' => p.danger,
        _ => p.warn,
    };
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
        .rounded(px(6.))
        .when(is_selected, |this| this.bg(p.tint))
        .cursor_pointer()
        .hover(move |style| style.bg(p.surface3))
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
                    p.fg_muted.opacity(0.35)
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
        .child(file_type_icon(&name, p).text_color(color))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(ui_px(12.))
                .text_color(color)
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
        .rounded(px(6.))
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
        .rounded(px(6.))
        .cursor_pointer()
        .text_size(ui_px(12.))
        .text_color(if active { p.fg } else { p.fg2 })
        .when(active, |this| this.bg(p.surface3))
        .hover(move |style| style.bg(p.surface3).text_color(p.fg))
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

/// 括号匹配：返回光标处括号及匹配括号的 UTF-8 字节范围（无匹配时为空）。
fn bracket_match_ranges(
    text: &gpui_component::input::Rope,
    cursor: usize,
) -> Vec<std::ops::Range<usize>> {
    fn is_open(byte: u8) -> bool {
        matches!(byte, b'(' | b'[' | b'{')
    }
    fn is_close(byte: u8) -> bool {
        matches!(byte, b')' | b']' | b'}')
    }
    fn partner(byte: u8) -> u8 {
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

fn file_type_icon(name: &str, p: Palette) -> gpui::Div {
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

fn md_mode_button(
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

fn settings_group(title: &str, p: Palette) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(16.))
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .overflow_hidden()
        .child(
            div()
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(p.border)
                .text_size(ui_px(12.))
                .text_color(p.fg_muted)
                .child(title.to_owned()),
        )
}

fn settings_row(label: &str, desc: &str, control: gpui::AnyElement, p: Palette) -> gpui::Div {
    h_flex()
        .items_center()
        .gap(px(16.))
        .px(px(12.))
        .py(px(10.))
        .border_b_1()
        .border_color(p.border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .w(px(210.))
                .flex_shrink_0()
                .child(div().child(label.to_owned()))
                .when(!desc.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(ui_px(12.))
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

fn settings_icon_button(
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
        .rounded(px(8.))
        .bg(p.surface2)
        .border_1()
        .border_color(p.border)
        .text_color(p.fg2)
        .text_size(ui_px(12.))
        .cursor_pointer()
        .hover(move |style| style.bg(p.surface3).text_color(p.fg))
        .on_click(on_click)
        .child(label)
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
        .py(px(5.))
        .rounded(px(8.))
        .bg(p.surface2)
        .border_1()
        .border_color(p.border)
        .text_size(ui_px(12.))
        .cursor_pointer()
        .hover(move |style| style.bg(p.surface3).text_color(p.fg))
        .on_click(on_click)
        .child(label)
}

impl AppShell {
    // ---- 文件树操作提示（使用平台 Input 弹窗不可行，使用轻量输入弹窗状态） ----

    /// 当前选中的文件夹相对路径（选中文件时取所在目录）。
    fn selected_dir_relative(&self) -> String {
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

    fn prompt_new_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn prompt_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn prompt_rename(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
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
    fn prompt_target_path(&self, base: &str) -> String {
        let root_name = self.workspace.name();
        if base.is_empty() {
            format!("{root_name}/")
        } else {
            format!("{root_name}/{base}/")
        }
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
    fn open_prompt_with_dynamic_title(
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

    fn close_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_state = None;
        self.sync_preview_visibility(cx);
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

    fn prompt_new_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn checkout_branch_action(&mut self, name: String, cx: &mut Context<Self>) {
        self.confirm = Some(ConfirmRequest {
            title: "签出分支",
            message: format!("将签出分支 “{name}”。未提交的工作区修改可能会与新分支冲突。"),
            action: ConfirmAction::CheckoutBranch(name),
            alternate: None,
            choose: false,
        });
        cx.notify();
    }

    fn do_checkout_branch_action(&mut self, name: String, cx: &mut Context<Self>) {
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

    fn stash_save_action(&mut self, cx: &mut Context<Self>) {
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

    fn git_stage_all_action(&mut self, cx: &mut Context<Self>) {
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

    fn git_toggle_stage(&mut self, file: String, cx: &mut Context<Self>) {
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

    fn git_rollback_file(&mut self, file: String, cx: &mut Context<Self>) {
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
}

impl AppShell {
    // ---- 会话恢复 / 最近工作区 / 升级检查 ----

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
    fn restore_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    fn remember_recent(&mut self, root: &Path) {
        self.session.touch_recent(root);
        if let Some(data_dir) = &self.data_dir {
            let _ = self.session.save(data_dir);
        }
    }

    /// 启动时在后台静默检查升级（每 24 小时至多一次），不阻塞 UI。
    fn spawn_upgrade_prefetch(&mut self, cx: &mut Context<Self>) {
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
    fn check_upgrade_async(&mut self, cx: &mut Context<Self>) {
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

    // ---- 大纲 ----

    /// 重新提取当前活动编辑器的大纲符号。
    fn refresh_outline(&mut self, cx: &Context<Self>) {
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

    fn render_outline_panel(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        if self.outline_path.is_none() {
            self.refresh_outline(cx);
        }
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p(px(12.))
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
                    .pl(px(6. + symbol.depth as f32 * 12.))
                    .pr(px(6.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.surface3))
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

    fn goto_outline_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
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

    // ---- 任务运行器 ----

    /// 根据当前工作区重新发现任务。
    fn refresh_tasks(&mut self) {
        if let Some(root) = self.workspace.root().map(Path::to_path_buf) {
            self.tasks = tasks::discover(&root);
        } else {
            self.tasks.clear();
        }
    }

    /// 汇总本地与远端诊断（用于「问题」面板）。
    fn collect_problems(&self, cx: &App) -> Vec<ProblemItem> {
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

    fn render_problems_panel(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let problems = self.collect_problems(cx);
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p(px(12.))
            .gap(px(4.))
            .text_size(ui_px(12.));
        let errors = problems
            .iter()
            .filter(|problem| problem.severity == 1)
            .count();
        let warnings = problems
            .iter()
            .filter(|problem| problem.severity == 2)
            .count();
        body = body.child(
            div()
                .px(px(6.))
                .text_size(ui_px(11.))
                .text_color(p.fg_muted)
                .child(format!("错误 {errors} · 警告 {warnings}")),
        );
        if problems.is_empty() {
            return body.child(
                div()
                    .px(px(6.))
                    .py(px(4.))
                    .text_size(ui_px(11.))
                    .text_color(p.fg_muted)
                    .child("当前没有诊断问题"),
            );
        }
        let mut list = div()
            .id("problems-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(2.));
        for (index, problem) in problems.into_iter().enumerate() {
            let (color, icon) = match problem.severity {
                1 => (p.danger, IconName::CircleAlert),
                2 => (p.warn, IconName::TriangleAlert),
                _ => (p.fg_muted, IconName::TriangleAlert),
            };
            let path = problem.path.clone();
            let relative = problem.relative.clone();
            let line = problem.line;
            let remote = problem.remote;
            list = list.child(
                div()
                    .id(("problem-item", index))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.surface3))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if remote {
                            this.open_remote_file_at(relative.clone(), line, cx);
                        } else {
                            this.jump_to_location(path.clone(), line, window, cx);
                        }
                    }))
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .items_center()
                            .child(Icon::new(icon).with_size(px(12.)).text_color(color))
                            .child(div().text_size(ui_px(11.)).text_color(p.fg_muted).child(
                                format!(
                                    "{}:{}:{}",
                                    problem.relative,
                                    problem.line + 1,
                                    problem.column + 1
                                ),
                            )),
                    )
                    .child(
                        div()
                            .pl(px(18.))
                            .text_size(ui_px(12.))
                            .text_color(p.fg2)
                            .child(problem.message),
                    ),
            );
        }
        body.child(list)
    }

    fn render_tasks_panel(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        if self.tasks.is_empty() && self.workspace.root().is_some() {
            self.refresh_tasks();
        }
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p(px(12.))
            .gap(px(6.))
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
                    .py(px(5.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .bg(p.surface)
                    .hover(move |style| style.bg(p.surface3))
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
    fn run_task(&mut self, task: Task, cx: &mut Context<Self>) {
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

    // ---- 分屏 ----

    /// 切换当前活动编辑器标签为左右分屏（再次执行合并回单栏）。
    fn toggle_split_editor(&mut self, cx: &mut Context<Self>) {
        self.pending_split = true;
        cx.notify();
    }

    /// 在渲染阶段应用分屏切换（需要 Window 创建右栏 EditorState）。
    fn apply_pending_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                        .folding(true)
                        .line_number(true)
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
                .folding(true)
                .line_number(true)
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

    // ---- Blame ----

    /// 切换当前编辑器标签的逐行 Blame 显示。
    fn toggle_blame(&mut self, cx: &mut Context<Self>) {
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

    // ---- 历史搜索 / rebase / cherry-pick ----

    fn search_git_log(&mut self, cx: &mut Context<Self>) {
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

    fn open_rebase_dialog(&mut self, upstream: &str, cx: &mut Context<Self>) {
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

    fn cycle_rebase_action(&mut self, index: usize, cx: &mut Context<Self>) {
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

    fn apply_rebase(&mut self, cx: &mut Context<Self>) {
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

    fn rebase_abort_action(&mut self, cx: &mut Context<Self>) {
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

    fn cherry_pick_commit(&mut self, id: String, cx: &mut Context<Self>) {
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

    fn is_remote_session(&self) -> bool {
        self.remote.session.is_some()
    }

    fn render_rebase_dialog(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let todos = self.git.rebase_todos.clone().unwrap_or_default();
        let mut dialog = div()
            .id("rebase-dialog")
            .w(px(560.))
            .max_h(px(480.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(18.))
            .rounded(px(16.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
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
                    .rounded(px(6.))
                    .cursor_pointer()
                    .bg(p.surface2)
                    .hover(move |style| style.bg(p.surface3))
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
                        .rounded(px(8.))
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
                        .rounded(px(8.))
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
                        .rounded(px(8.))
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
            .bg(gpui::rgba(0x00000080))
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

impl Render for AppShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 统一由当前状态推导预览窗口显隐（浮层出现/消失、标签切换都会在这里生效）
        self.sync_preview_visibility(cx);
        self.viewport_height = f32::from(window.viewport_size().height);
        if self.pending_split || self.pending_split_right.is_some() {
            self.apply_pending_split(window, cx);
        }
        // 处理快速打开选中的文件（渲染阶段才能拿到 window）
        if let Some(path) = self.pending_open.take() {
            self.overlay = OverlayMode::None;
            self.open_file(path, window, cx);
        }
        if let Some(text) = self.pending_reload_text.take()
            && let Some(TabContent::Editor { state, .. }) =
                self.tabs.get(self.active_tab).map(|tab| &tab.content)
        {
            let state = state.clone();
            state.update(cx, |state, cx| {
                state.set_value(text, window, cx);
            });
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                tab.dirty = false;
            }
        }
        if let Some((state, edits)) = self.pending_edits.take() {
            state.update(cx, |state, cx| {
                state.apply_lsp_edits(&edits, window, cx);
            });
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                tab.dirty = true;
            }
        }
        if self.pending_clear_commit_message {
            self.pending_clear_commit_message = false;
            self.git_message.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
            self.git_sidebar_message.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
        }
        if let Some(path) = self.pending_preview.take() {
            self.open_preview_for_path(path, PreviewKind::Markdown, window, cx);
        }
        if let Some((relative, text)) = self.pending_remote_editor.take() {
            self.create_remote_editor(relative, text, window, cx);
        }
        if let Some((relative, line)) = self.pending_remote_line.clone() {
            let active_remote = self
                .tabs
                .get(self.active_tab)
                .and_then(|tab| tab.remote.as_ref())
                .is_some_and(|target| target.relative == relative);
            if active_remote {
                self.pending_remote_line = None;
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
        }
        let p = self.palette();
        let tabbar: gpui::AnyElement = self.render_tabbar(p, window, cx).into_any_element();
        let active = self.active_tab;
        let tab_info = self.tabs.get(active).map(|tab| {
            (
                tab.title.clone(),
                tab.path.clone(),
                tab.dirty,
                tab.remote.clone(),
                match &tab.content {
                    TabContent::Editor { language, .. } => {
                        TabVisual::Editor(language.display_name())
                    }
                    TabContent::SplitEditor { .. } => TabVisual::Split,
                    TabContent::Preview { kind, zoom, .. } => TabVisual::Preview(*kind, *zoom),
                    TabContent::Browser { .. } => TabVisual::Browser,
                    TabContent::Terminal { .. } => TabVisual::Terminal,
                    TabContent::Settings => TabVisual::Settings,
                    TabContent::GitCommit => TabVisual::GitCommit,
                    TabContent::Welcome => TabVisual::Welcome,
                },
            )
        });
        let (tab_title, tab_path, tab_dirty, tab_remote, tab_visual) =
            tab_info.unwrap_or((String::new(), None, false, None, TabVisual::Welcome));
        let no_tabs = self.tabs.is_empty();

        let breadcrumb: gpui::AnyElement = if no_tabs {
            div().into_any_element()
        } else if let Some(target) = &tab_remote {
            let mut crumbs: Vec<String> =
                target.relative.split('/').map(ToOwned::to_owned).collect();
            let mut bar = h_flex()
                .gap(px(6.))
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_color(p.fg_muted)
                .text_size(ui_px(12.));
            let total = crumbs.len();
            for (index, crumb) in crumbs.drain(..).enumerate() {
                if index > 0 {
                    bar = bar.child("›");
                }
                if index + 1 == total {
                    bar = bar.child(div().text_color(p.fg2).child(crumb));
                } else {
                    bar = bar.child(crumb);
                }
            }
            bar.into_any_element()
        } else if let Some(path) = &tab_path {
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
                let md_mode = self
                    .tabs
                    .get(active)
                    .map(|tab| tab.md_mode)
                    .unwrap_or(MdMode::Source);
                let md_preview = self.tabs.get(active).and_then(|tab| tab.md_preview.clone());
                let is_markdown = self
                    .tabs
                    .get(active)
                    .and_then(|tab| match &tab.content {
                        TabContent::Editor { language, .. } => {
                            Some(*language == LanguageKind::Markdown)
                        }
                        _ => None,
                    })
                    .unwrap_or(false);
                match state {
                    Some(state) => {
                        // 编辑器头部工具行：固定高度 + 整行下边框（面包屑、自动换行、模式切换共用）
                        let mut header_row = h_flex()
                            .items_center()
                            .gap(px(8.))
                            .h(px(36.))
                            .px(px(16.))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .border_b_1()
                            .border_color(p.border);
                        header_row =
                            header_row.child(div().flex_1().min_w(px(0.)).child(breadcrumb));
                        // 自动换行开关：只作用于当前标签，不修改全局默认设置
                        let cur_index = active;
                        let global_wrap = self.settings.editor.word_wrap;
                        let wrap_on = self
                            .tabs
                            .get(cur_index)
                            .map(|tab| tab.effective_word_wrap(global_wrap))
                            .unwrap_or(global_wrap);
                        header_row = header_row.child(
                            div()
                                .id("editor-word-wrap")
                                .flex()
                                .items_center()
                                .flex_shrink_0()
                                .gap(px(4.))
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(8.))
                                .text_size(ui_px(12.))
                                .cursor_pointer()
                                .text_color(if wrap_on { p.fg } else { p.fg2 })
                                .when(wrap_on, |this| this.bg(p.surface3))
                                .hover(move |style| style.bg(p.surface3).text_color(p.fg))
                                .tooltip(move |window, cx| {
                                    Tooltip::new("自动换行：长行在编辑区宽度内折行显示")
                                        .build(window, cx)
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let global = this.settings.editor.word_wrap;
                                    if let Some(tab) = this.tabs.get_mut(cur_index) {
                                        let next = !tab.effective_word_wrap(global);
                                        tab.word_wrap = Some(next);
                                        if next == global {
                                            tab.word_wrap = None;
                                        }
                                        let target = match &tab.content {
                                            TabContent::Editor { state, .. } => Some(state.clone()),
                                            TabContent::SplitEditor { left, .. } => {
                                                Some(left.clone())
                                            }
                                            _ => None,
                                        };
                                        if let Some(state) = target {
                                            state.update(cx, |state, cx| {
                                                state.set_soft_wrap(next, window, cx);
                                            });
                                        }
                                    }
                                    cx.notify();
                                }))
                                .child(Icon::new(IconName::TextWrap).with_size(px(14.)))
                                .child("自动换行"),
                        );
                        if is_markdown {
                            header_row = header_row.child(
                                h_flex()
                                    .id("md-mode-switch")
                                    .flex_shrink_0()
                                    .gap(px(2.))
                                    .p(px(2.))
                                    .rounded(px(10.))
                                    .bg(p.surface2)
                                    .border_1()
                                    .border_color(p.border)
                                    .child(md_mode_button(
                                        "md-mode-source",
                                        "源码",
                                        md_mode == MdMode::Source,
                                        p,
                                        cx.listener(|this, _, window, cx| {
                                            this.set_md_mode(MdMode::Source, window, cx);
                                        }),
                                    ))
                                    .child(md_mode_button(
                                        "md-mode-preview",
                                        "预览",
                                        md_mode == MdMode::Preview,
                                        p,
                                        cx.listener(|this, _, window, cx| {
                                            this.set_md_mode(MdMode::Preview, window, cx);
                                        }),
                                    ))
                                    .child(md_mode_button(
                                        "md-mode-split",
                                        "分屏",
                                        md_mode == MdMode::Split,
                                        p,
                                        cx.listener(|this, _, window, cx| {
                                            this.set_md_mode(MdMode::Split, window, cx);
                                        }),
                                    )),
                            );
                        }
                        let find_bar = self.render_find_bar(p, window, cx);
                        let mut page = div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.))
                            .child(header_row)
                            .child(find_bar);
                        let blame = self.render_blame_column(p, cx);
                        let editor_pane =
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .min_h(px(0.))
                                .child(editor_element(
                                    &state,
                                    &self.settings,
                                    tab_path.as_deref(),
                                    &self.available_mono_fonts,
                                    &default_mono_font(cx),
                                ));
                        let preview_pane: gpui::AnyElement = match (&md_preview, md_mode) {
                            (Some(view), MdMode::Preview) => div()
                                .flex_1()
                                .min_h(px(0.))
                                .child(view.clone())
                                .into_any_element(),
                            (Some(view), MdMode::Split) => h_flex()
                                .flex_1()
                                .min_h(px(0.))
                                .items_stretch()
                                .child(editor_pane)
                                .child(div().w(px(1.)).h_full().bg(p.border).flex_shrink_0())
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .min_h(px(0.))
                                        .child(view.clone()),
                                )
                                .into_any_element(),
                            _ => h_flex()
                                .flex_1()
                                .min_h(px(0.))
                                .items_stretch()
                                .child(editor_pane)
                                .when_some(blame, |this, blame| this.child(blame))
                                .into_any_element(),
                        };
                        page = page.child(preview_pane);
                        let (errors, warnings, message) = self.active_diagnostics.clone();
                        if errors > 0 || warnings > 0 {
                            page = page.child(
                                h_flex()
                                    .id("diagnostics-bar")
                                    .flex_shrink_0()
                                    .gap(px(8.))
                                    .items_center()
                                    .px(px(16.))
                                    .py(px(4.))
                                    .border_t_1()
                                    .border_color(p.border)
                                    .bg(p.side_bg)
                                    .text_size(ui_px(11.))
                                    .cursor_pointer()
                                    .text_color(if errors > 0 { p.danger } else { p.warn })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.panel = Panel::Problems;
                                        this.side_open = true;
                                        cx.notify();
                                    }))
                                    .child(format!("⊗ {errors}  ⚠ {warnings}"))
                                    .when(!message.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .text_color(p.fg2)
                                                .child(message),
                                        )
                                    }),
                            );
                        }
                        page.into_any_element()
                    }
                    None => div().into_any_element(),
                }
            }
            TabVisual::Split => {
                let split = self.tabs.get(active).and_then(|tab| match &tab.content {
                    TabContent::SplitEditor {
                        left,
                        right,
                        left_path,
                        right_language,
                        right_path,
                        ..
                    } => Some((
                        left.clone(),
                        right.clone(),
                        left_path.clone(),
                        *right_language,
                        right_path.clone(),
                    )),
                    _ => None,
                });
                match split {
                    Some((left, right, left_path, right_language, right_path)) => {
                        let left_title = left_path
                            .as_ref()
                            .and_then(|path| path.file_name())
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "左栏".into());
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.))
                            .child(
                                h_flex()
                                    .h(px(36.))
                                    .px(px(16.))
                                    .flex_shrink_0()
                                    .items_center()
                                    .border_b_1()
                                    .border_color(p.border)
                                    .child(breadcrumb),
                            )
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .items_stretch()
                                    .gap(px(1.))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .min_h(px(0.))
                                            .child(
                                                h_flex()
                                                    .h(px(28.))
                                                    .px(px(12.))
                                                    .items_center()
                                                    .gap(px(6.))
                                                    .border_b_1()
                                                    .border_color(p.border)
                                                    .text_size(ui_px(11.))
                                                    .text_color(p.fg_muted)
                                                    .child(left_title)
                                                    .child(div().flex_1())
                                                    .child(
                                                        div()
                                                            .id("split-close")
                                                            .px(px(6.))
                                                            .py(px(2.))
                                                            .rounded(px(6.))
                                                            .bg(p.surface2)
                                                            .cursor_pointer()
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.pending_split = true;
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child("退出分屏"),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_h(px(0.))
                                                    .child(editor_element(&left, &self.settings, tab_path.as_deref(), &self.available_mono_fonts, &default_mono_font(cx))),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .min_h(px(0.))
                                            .child(
                                                h_flex()
                                                    .h(px(28.))
                                                    .px(px(12.))
                                                    .items_center()
                                                    .gap(px(6.))
                                                    .border_b_1()
                                                    .border_color(p.border)
                                                    .text_size(ui_px(11.))
                                                    .text_color(p.fg_muted)
                                                    .child(format!(
                                                        "右栏 · {}",
                                                        right_path
                                                            .as_ref()
                                                            .and_then(|path| path.file_name())
                                                            .map(|name| name.to_string_lossy().into_owned())
                                                            .unwrap_or_else(|| right_language.display_name().to_owned())
                                                    ))
                                                    .child(div().flex_1())
                                                    .child(
                                                        div()
                                                            .id("split-open-right")
                                                            .px(px(6.))
                                                            .py(px(2.))
                                                            .rounded(px(6.))
                                                            .bg(p.surface2)
                                                            .cursor_pointer()
                                                            .on_click(cx.listener(|this, _, window, cx| {
                                                                if this.remote.session.is_some() {
                                                                    this.show_toast("分屏右栏仅支持本地文件");
                                                                    cx.notify();
                                                                    return;
                                                                }
                                                                this.open_overlay(OverlayMode::SplitOpen, window, cx);
                                                            }))
                                                            .child("打开文件…"),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_h(px(0.))
                                                    .child(editor_element(&right, &self.settings, tab_path.as_deref(), &self.available_mono_fonts, &default_mono_font(cx))),
                                            ),
                                    ),
                            )
                            .into_any_element()
                    }
                    None => div().into_any_element(),
                }
            }
            TabVisual::Preview(kind, zoom) => {
                let preview_locked = self.tabs.get(active).is_some_and(|tab| {
                    matches!(&tab.content, TabContent::Preview { locked: true, .. })
                });
                let show_source = self.tabs.get(active).is_some_and(|tab| {
                    matches!(
                        &tab.content,
                        TabContent::Preview {
                            show_source: true,
                            ..
                        }
                    )
                });
                let md_mode = self
                    .tabs
                    .get(active)
                    .and_then(|tab| match &tab.content {
                        TabContent::Preview { md_mode, .. } => Some(*md_mode),
                        _ => None,
                    })
                    .unwrap_or(MdMode::Preview);
                if kind == PreviewKind::Image {
                    let image = tab_path
                        .as_deref()
                        .and_then(crate::preview_image::load_native_image);
                    match image {
                        Some(data) => {
                            let src = gpui::ImageSource::from(std::sync::Arc::new(data));
                            let image_pan = self.image_pan;
                            let zoom_label = format!("{}%", (zoom * 100.).round() as i32);
                            let meta_label = tab_path
                                .as_deref()
                                .and_then(crate::preview_image::image_meta)
                                .map(|meta| {
                                    if meta.width > 0 && meta.height > 0 {
                                        format!(
                                            "{} × {} · {}",
                                            meta.width, meta.height, meta.format
                                        )
                                    } else {
                                        meta.format.to_owned()
                                    }
                                })
                                .unwrap_or_default();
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
                                        .text_size(ui_px(12.))
                                        .child("图片预览")
                                        .when(!meta_label.is_empty(), |this| {
                                            this.child(
                                                div()
                                                    .text_size(ui_px(11.))
                                                    .text_color(p.fg_muted)
                                                    .child(meta_label),
                                            )
                                        })
                                        .child(div().flex_1())
                                        .child(tool_button(
                                            "image-zoom-out",
                                            IconName::ZoomOut,
                                            p,
                                            cx.listener(|this, _, _, cx| {
                                                this.adjust_preview_zoom(-0.25, cx);
                                            }),
                                        ))
                                        .child(
                                            div()
                                                .text_size(ui_px(12.))
                                                .text_color(p.fg)
                                                .child(zoom_label),
                                        )
                                        .child(tool_button(
                                            "image-zoom-in",
                                            IconName::ZoomIn,
                                            p,
                                            cx.listener(|this, _, _, cx| {
                                                this.adjust_preview_zoom(0.25, cx);
                                            }),
                                        ))
                                        .child(
                                            h_flex()
                                                .gap(px(6.))
                                                .items_center()
                                                .text_size(ui_px(11.))
                                                .child(
                                                    div()
                                                        .id("image-zoom-reset")
                                                        .px(px(6.))
                                                        .py(px(2.))
                                                        .rounded(px(6.))
                                                        .bg(p.surface2)
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.set_preview_zoom(1.0, cx);
                                                        }))
                                                        .child("100%"),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("image-viewport")
                                        .relative()
                                        .flex_1()
                                        .min_h(px(0.))
                                        .bg(p.surface)
                                        .overflow_hidden()
                                        .cursor_pointer()
                                        .on_scroll(cx.listener(
                                            |this, event: &gpui::ScrollEvent, _, cx| {
                                                // Ctrl/⌘ + 滚轮缩放；普通滚轮仍可滚动
                                                if event.modifiers.control
                                                    || event.modifiers.platform
                                                {
                                                    let delta = f32::from(
                                                        event.delta.pixel_delta(px(1.)).y,
                                                    );
                                                    let step = if delta < 0. { 0.1 } else { -0.1 };
                                                    this.adjust_preview_zoom(step, cx);
                                                    cx.stop_propagation();
                                                }
                                            },
                                        ))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                                this.image_pan_origin = Some((
                                                    f32::from(event.position.x),
                                                    f32::from(event.position.y),
                                                    this.image_pan,
                                                ));
                                                this.image_dragging = true;
                                                cx.notify();
                                            }),
                                        )
                                        .on_mouse_move(cx.listener(
                                            |this, event: &gpui::MouseMoveEvent, _, cx| {
                                                if let Some((origin_x, origin_y, base)) =
                                                    this.image_pan_origin
                                                    && event.pressed_button
                                                        == Some(MouseButton::Left)
                                                {
                                                    this.image_pan = (
                                                        base.0 + f32::from(event.position.x)
                                                            - origin_x,
                                                        base.1 + f32::from(event.position.y)
                                                            - origin_y,
                                                    );
                                                    cx.notify();
                                                }
                                            },
                                        ))
                                        .on_mouse_up(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                this.image_pan_origin = None;
                                                this.image_dragging = false;
                                                cx.notify();
                                            }),
                                        )
                                        .on_mouse_up_out(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                this.image_pan_origin = None;
                                                this.image_dragging = false;
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            div()
                                                .relative()
                                                .left(px(image_pan.0))
                                                .top(px(image_pan.1))
                                                .child(
                                                    gpui::img(src)
                                                        .object_fit(gpui::ObjectFit::Contain)
                                                        .size(px(480.) * zoom),
                                                ),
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
                } else if kind == PreviewKind::Html && show_source {
                    let source = tab_path
                        .as_deref()
                        .and_then(|path| std::fs::read_to_string(path).ok())
                        .unwrap_or_default();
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
                                .text_size(ui_px(12.))
                                .child("HTML 源码")
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .id("preview-source-toggle")
                                        .px(px(8.))
                                        .py(px(2.))
                                        .rounded(px(6.))
                                        .bg(p.surface2)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_preview_show_source(false, cx);
                                        }))
                                        .child("返回预览"),
                                ),
                        )
                        .child(
                            div()
                                .id("html-source-view")
                                .flex_1()
                                .min_h(px(0.))
                                .overflow_y_scroll()
                                .bg(p.surface)
                                .p(px(14.))
                                .child(div().text_size(ui_px(12.)).text_color(p.fg2).child(source)),
                        )
                        .into_any_element()
                } else {
                    let view = self.tabs.get(active).and_then(|tab| match &tab.content {
                        TabContent::Preview { view, .. } => Some(view.clone()),
                        _ => None,
                    });
                    let source_text = tab_path
                        .as_deref()
                        .and_then(|path| std::fs::read_to_string(path).ok())
                        .unwrap_or_default();
                    let inner: gpui::AnyElement = match view {
                        Some(view) => {
                            let opacity = if show_source { 0.0 } else { 1.0 };
                            if kind == PreviewKind::Markdown && md_mode == MdMode::Source {
                                div()
                                    .id("md-source-view")
                                    .flex_1()
                                    .min_h(px(0.))
                                    .overflow_y_scroll()
                                    .bg(p.bg)
                                    .px(px(20.))
                                    .pb(px(16.))
                                    .child(div().text_color(p.fg2).child(source_text.clone()))
                                    .into_any_element()
                            } else if kind == PreviewKind::Markdown && md_mode == MdMode::Split {
                                h_flex()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .items_stretch()
                                    .child(
                                        div()
                                            .id("md-split-source")
                                            .flex_1()
                                            .min_w(px(0.))
                                            .min_h(px(0.))
                                            .overflow_y_scroll()
                                            .bg(p.bg)
                                            .border_r_1()
                                            .border_color(p.border)
                                            .px(px(14.))
                                            .child(
                                                div()
                                                    .text_size(ui_px(12.))
                                                    .text_color(p.fg2)
                                                    .child(source_text.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .min_h(px(0.))
                                            .opacity(opacity)
                                            .child(view),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .opacity(opacity)
                                    .child(view)
                                    .into_any_element()
                            }
                        }
                        None => div().into_any_element(),
                    };
                    let page = div()
                        .relative()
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
                                .text_size(ui_px(12.))
                                .child(match kind {
                                    PreviewKind::Markdown => "Markdown 预览 · WebView2",
                                    PreviewKind::Html => "HTML 预览 · WebView2",
                                    PreviewKind::Image => "图片预览",
                                })
                                .child(div().flex_1())
                                .when(kind == PreviewKind::Markdown, |this| {
                                    this.child(
                                        h_flex()
                                            .id("md-mode-switch")
                                            .gap(px(2.))
                                            .p(px(2.))
                                            .rounded(px(10.))
                                            .bg(p.surface2)
                                            .child(md_mode_button(
                                                "md-mode-source",
                                                "源码",
                                                md_mode == MdMode::Source,
                                                p,
                                                cx.listener(|this, _, window, cx| {
                                                    this.set_md_mode(MdMode::Source, window, cx);
                                                }),
                                            ))
                                            .child(md_mode_button(
                                                "md-mode-preview",
                                                "预览",
                                                md_mode == MdMode::Preview,
                                                p,
                                                cx.listener(|this, _, window, cx| {
                                                    this.set_md_mode(MdMode::Preview, window, cx);
                                                }),
                                            ))
                                            .child(md_mode_button(
                                                "md-mode-split",
                                                "分屏",
                                                md_mode == MdMode::Split,
                                                p,
                                                cx.listener(|this, _, window, cx| {
                                                    this.set_md_mode(MdMode::Split, window, cx);
                                                }),
                                            )),
                                    )
                                })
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
                                )
                                .child(
                                    div()
                                        .id("preview-lock-toggle")
                                        .flex()
                                        .items_center()
                                        .gap(px(4.))
                                        .px(px(8.))
                                        .py(px(2.))
                                        .rounded(px(6.))
                                        .bg(if preview_locked {
                                            p.surface3
                                        } else {
                                            p.surface2
                                        })
                                        .text_color(if preview_locked { p.fg } else { p.fg2 })
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_preview_lock(cx);
                                        }))
                                        .child(
                                            Icon::new(if preview_locked {
                                                IconName::Lock
                                            } else {
                                                IconName::LockOpen
                                            })
                                            .with_size(px(11.)),
                                        )
                                        .child(if preview_locked {
                                            "已锁定"
                                        } else {
                                            "锁定"
                                        }),
                                )
                                .when(kind == PreviewKind::Html, |this| {
                                    this.child(
                                        div()
                                            .id("preview-source-toggle")
                                            .px(px(8.))
                                            .py(px(2.))
                                            .rounded(px(6.))
                                            .bg(p.surface2)
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_preview_show_source(true, cx);
                                            }))
                                            .child("查看源码"),
                                    )
                                }),
                        )
                        .child(inner);
                    page.into_any_element()
                }
            }
            TabVisual::Browser => {
                let (view, url) = self
                    .tabs
                    .get(active)
                    .and_then(|tab| match &tab.content {
                        TabContent::Browser { view, url } => Some((view.clone(), url.clone())),
                        _ => None,
                    })
                    .unwrap_or_else(|| {
                        (
                            cx.new(|_| PreviewView::new_browser("about:blank", "data")),
                            String::new(),
                        )
                    });
                let tab_index = active;
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .child(
                        h_flex()
                            .h(px(38.))
                            .px(px(10.))
                            .gap(px(6.))
                            .items_center()
                            .border_b_1()
                            .border_color(p.border)
                            .bg(p.surface2)
                            .child(tool_button(
                                "browser-back",
                                IconName::ArrowLeft,
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(TabContent::Browser { view, .. }) =
                                        this.tabs.get(tab_index).map(|tab| &tab.content)
                                    {
                                        view.read(cx).go_back();
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(tool_button(
                                "browser-forward",
                                IconName::ArrowRight,
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(TabContent::Browser { view, .. }) =
                                        this.tabs.get(tab_index).map(|tab| &tab.content)
                                    {
                                        view.read(cx).go_forward();
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(tool_button(
                                "browser-reload",
                                IconName::RotateCw,
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(TabContent::Browser { view, .. }) =
                                        this.tabs.get(tab_index).map(|tab| &tab.content)
                                    {
                                        view.read(cx).reload();
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(
                                div()
                                    .id("browser-url")
                                    .flex_1()
                                    .min_w(px(0.))
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded(px(8.))
                                    .bg(p.surface)
                                    .border_1()
                                    .border_color(p.border)
                                    .text_size(ui_px(12.))
                                    .text_color(p.fg)
                                    .cursor_pointer()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .hover(move |style| style.bg(p.surface3))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let current = this
                                            .tabs
                                            .get(tab_index)
                                            .and_then(|tab| match &tab.content {
                                                TabContent::Browser { url, .. } => {
                                                    Some(url.clone())
                                                }
                                                _ => None,
                                            })
                                            .unwrap_or_default();
                                        this.open_prompt(
                                            "输入网址",
                                            "https://example.com",
                                            &current,
                                            PromptAction::BrowserNavigate(tab_index),
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(url.clone()),
                            )
                            .child(tool_button(
                                "browser-devtools",
                                IconName::Bug,
                                p,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(TabContent::Browser { view, .. }) =
                                        this.tabs.get(tab_index).map(|tab| &tab.content)
                                    {
                                        view.read(cx).open_devtools();
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(div().flex_1().min_h(px(0.)).child(view))
                    .into_any_element()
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
                            .text_size(ui_px(12.))
                            .when(selected, |this| this.bg(p.surface3).text_color(p.fg))
                            .hover(move |style| style.bg(p.surface3))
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
                            .text_size(ui_px(12.))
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
            TabVisual::Split => "分屏",
            TabVisual::Preview(PreviewKind::Markdown, _) => "Markdown 预览",
            TabVisual::Preview(PreviewKind::Html, _) => "HTML 预览",
            TabVisual::Preview(PreviewKind::Image, _) => "图片预览",
            TabVisual::Browser => "浏览器",
            TabVisual::Terminal => "终端",
            TabVisual::Settings => "设置",
            TabVisual::GitCommit => "Git",
            TabVisual::Welcome => "",
        };
        let diagnostic_counts = if let Some(target) = &tab_remote {
            let uri = self.remote_uri_for_target(target);
            let diagnostics = self
                .remote_diagnostics
                .get(&uri)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let mut errors = 0;
            let mut warnings = 0;
            for diagnostic in diagnostics {
                match diagnostic.severity {
                    Some(lsp_types::DiagnosticSeverity::ERROR) => errors += 1,
                    Some(lsp_types::DiagnosticSeverity::WARNING) => warnings += 1,
                    _ => {}
                }
            }
            (errors, warnings)
        } else {
            tab_path
                .as_ref()
                .map(|path| {
                    self.lsp
                        .diagnostic_counts(&openstark_lsp::path_to_uri(path))
                })
                .unwrap_or((0, 0))
        };
        // 状态栏三项取当前文件的局部设置（无文件时用全局默认）
        let current_tab = self.tabs.get(self.active_tab);
        let space_width = current_tab
            .map(|tab| tab.tab_size)
            .unwrap_or(self.effective_tab_size());
        if let Some(tab) = current_tab {
            self.status_encoding = tab.encoding.clone();
            self.status_eol = tab.eol.clone();
        }
        // 文件信息：大小 / 行数 / 字数
        let file_info = self.active_file_info(cx);
        // 应用内存占用
        let memory_label = app_memory_label();
        let workspace_name = self.workspace.name();
        let remote_label = match self.remote.status() {
            RemoteStatus::Local => format!("本地 · {workspace_name}"),
            RemoteStatus::Connecting(name) => format!("连接中 · {name}"),
            RemoteStatus::Connected(label) => label,
        };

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
            .text_size(ui_px(12.))
            .child(
                div()
                    .id("status-diagnostics")
                    .cursor_pointer()
                    .hover(move |style| style.text_color(p.fg))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.panel = Panel::Problems;
                        this.side_open = true;
                        cx.notify();
                    }))
                    .child(format!(
                        "⊗ {}  ⚠ {}",
                        diagnostic_counts.0, diagnostic_counts.1
                    )),
            )
            .child(div().flex_1())
            .child(if tab_dirty {
                "未保存".to_owned()
            } else {
                String::new()
            })
            .child(remote_label)
            .when(!file_info.is_empty(), |this| this.child(file_info))
            .child(self.render_status_dropdown_trigger(
                "status-tab-size",
                format!("空格: {space_width}"),
                0,
                p,
                cx,
            ))
            .child(self.render_status_dropdown_trigger(
                "status-encoding",
                self.status_encoding.clone(),
                1,
                p,
                cx,
            ))
            .child(self.render_status_dropdown_trigger(
                "status-eol",
                if self.status_eol == "CRLF" {
                    "CRLF · Windows".to_owned()
                } else {
                    "LF · Linux".to_owned()
                },
                2,
                p,
                cx,
            ))
            .when(!language.is_empty(), |this| {
                this.child(
                    div()
                        .id("status-language")
                        .px(px(4.))
                        .rounded(px(4.))
                        .bg(p.surface2)
                        .child(language),
                )
            })
            .child(
                div()
                    .id("status-memory")
                    .cursor_pointer()
                    .hover(move |style| style.text_color(p.fg))
                    .tooltip(move |window, cx| {
                        Tooltip::new("点击查看内存占用详情").build(window, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.memory_panel_open = !this.memory_panel_open;
                        if this.memory_panel_open {
                            this.memory_processes = process_memory_snapshot();
                        }
                        cx.notify();
                    }))
                    .child(memory_label),
            );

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

        let ui_font_size = self.settings.appearance.ui_font_size.clamp(11.0, 16.0);
        let ui_family = ui_font_family(&self.settings, &self.available_ui_fonts);
        let mut root = div()
            .id("app-root")
            .relative()
            .flex()
            .size_full()
            .bg(p.bg)
            .text_color(p.fg)
            .font(ui_font(&ui_family))
            .text_size(px(ui_font_size))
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
            }))
            .on_action(cx.listener(|this, _: &ToggleSplitEditor, _, cx| {
                this.toggle_split_editor(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleBlame, _, cx| {
                this.toggle_blame(cx);
            }))
            .on_action(cx.listener(|this, _: &InputSearch, window, cx| {
                this.open_find_bar(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &InputReplace, window, cx| {
                this.open_find_bar(true, window, cx);
            }))
            .on_drag_move::<NotifResize>(cx.listener(
                |this, event: &gpui::DragMoveEvent<NotifResize>, _, cx| {
                    if let Some((origin_x, origin_y, origin_w, origin_h, axis)) =
                        this.notif_resize_origin
                    {
                        let dx = f32::from(event.event.position.x) - origin_x;
                        let dy = f32::from(event.event.position.y) - origin_y;
                        let mut next_w = origin_w;
                        let mut next_h = origin_h;
                        if axis == 0 || axis == 2 {
                            next_w = (origin_w + dx).clamp(240., 760.);
                        }
                        if axis == 1 || axis == 2 {
                            next_h = (origin_h - dy).clamp(200., 640.);
                        }
                        if (next_w - this.notif_size.0).abs() > 0.5
                            || (next_h - this.notif_size.1).abs() > 0.5
                        {
                            this.notif_size = (next_w, next_h);
                            cx.notify();
                        }
                    }
                },
            ))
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
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    // 标签栏内的点击（标签、更多标签按钮）不在这里关闭下拉，
                    // 否则会在按钮 on_click 之前把刚打开的下拉立刻复位。
                    let in_tabbar = f32::from(event.position.y) <= TABBAR_HEIGHT;
                    this.notif_resize_origin = None;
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
                    if this.tab_overflow_open && !in_tabbar {
                        this.tab_overflow_open = false;
                        cx.notify();
                    }
                    if this.status_dropdown.is_some() {
                        this.status_dropdown = None;
                        cx.notify();
                    }
                    if this.memory_panel_open {
                        this.memory_panel_open = false;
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
            );

        if !self.focus_mode {
            root = root.child(self.render_activity(p, cx));
            if self.side_open {
                root = root.child(self.render_sidebar(p, cx));
            }
        }

        root = root.child(main);

        if !self.focus_mode && self.side_open {
            root = root.child(self.render_sidebar_resizer(p, cx));
        }

        // 字体下拉候选（编辑器字体 / 界面字体）：按触发器 bounds 定位在下方，避让窗口边缘
        if let Some(kind) = self.font_dropdown
            && self
                .tabs
                .get(self.active_tab)
                .is_some_and(|tab| matches!(tab.content, TabContent::Settings))
        {
            let anchor = match kind {
                FontDropdown::Editor => self.editor_font_anchor.get(),
                FontDropdown::Ui => self.ui_font_anchor.get(),
            };
            if let Some(anchor) = anchor {
                let (options, current, is_editor) = match kind {
                    FontDropdown::Editor => {
                        let default_family = default_mono_font(cx);
                        let current = editor_font_family(
                            &self.settings,
                            &self.available_mono_fonts,
                            &default_family,
                        );
                        let mut options = self.available_mono_fonts.clone();
                        if options.is_empty() {
                            options.push(current.clone());
                        }
                        (options, current, true)
                    }
                    FontDropdown::Ui => {
                        let current = ui_font_family(&self.settings, &self.available_ui_fonts);
                        let mut options = vec![String::new()];
                        options.extend(self.available_ui_fonts.iter().cloned());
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
                    .rounded(px(12.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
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
                            .py(px(5.))
                            .rounded(px(6.))
                            .text_size(ui_px(12.))
                            .font_family(if family.is_empty() {
                                ".SystemUIFont".into()
                            } else {
                                family.clone()
                            })
                            .cursor_pointer()
                            .text_color(if active { p.fg } else { p.fg2 })
                            .when(active, |this| this.bg(p.surface3))
                            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if is_editor {
                                    this.settings.editor.font_family = family_for_click.clone();
                                } else {
                                    this.settings.appearance.ui_font_family =
                                        family_for_click.clone();
                                }
                                this.font_dropdown = None;
                                apply_editor_font(&this.settings, cx);
                                this.persist_settings();
                                cx.notify();
                            }))
                            .child(label),
                    );
                }
                root = root.child(list);
            }
        }
        // 状态栏下拉与内存查看器（位于最上层，盖住内容与预览）
        if let Some(kind) = self.status_dropdown {
            root = root.child(self.render_status_dropdown(p, kind, cx));
        }
        if self.memory_panel_open {
            root = root.child(self.render_memory_panel(p, cx));
        }
        // 标签溢出下拉在根容器最后绘制，盖在主区内容之上
        if self.tab_overflow_open && self.tabs.len() > self.visible_tab_count {
            root = root.child(self.render_tab_overflow_popup(p, self.visible_tab_count, cx));
        }
        if self.context_menu.is_some() {
            root = root.child(self.render_context_menu(p, cx));
        }
        if self.menu_open {
            root = root.child(self.render_menu_popover(p, cx));
            if let Some(group) = self.menu_sub {
                root = root.child(self.render_menu_sub(p, group, cx));
            }
        }
        if self.notifications_open {
            root = root.child(self.render_notifications_popover(p, cx));
        }
        if self.overlay != OverlayMode::None {
            root = root.child(self.render_overlay(p, cx));
        }
        if self.git.branch_popover {
            root = root.child(self.render_branch_popup(p, window, cx));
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
                        .text_size(ui_px(12.))
                        .hover(move |style| style.bg(p.surface3))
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
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("查找引用（{}）", locations.len())),
                        )
                        .child(list),
                );
            root = root.child(references_panel);
        }

        if self.remote.form.is_some() {
            let dialog = self.render_connect_dialog(p, cx);
            root = root.child(dialog);
        }

        if self.git.rebase_todos.is_some() {
            let dialog = self.render_rebase_dialog(p, cx);
            root = root.child(dialog);
        }

        if self.prompt_state.is_some() {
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
                                        .rounded(px(8.))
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
                                        .rounded(px(8.))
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
            root = root.child(prompt_el);
        }

        if self.workspace_switch.is_some() {
            let dialog = self.render_workspace_switch_dialog(p, cx);
            root = root.child(dialog);
        }

        if let Some(request) = self.confirm.clone() {
            root = root.child(self.render_confirm_dialog(request, p, cx));
        }

        if let Some(toast) = self.toast.as_ref() {
            let title = toast.title.clone();
            let message = toast.message.clone();
            let expanded = toast.expanded;
            let long = notification_is_long(&message);
            let mut body = div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .flex_1()
                .min_w(px(0.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(ui_px(12.))
                        .text_color(p.fg2)
                        .child(if expanded {
                            message.clone()
                        } else {
                            notification_preview(&message)
                        }),
                );
            if long {
                body = body.child(
                    div()
                        .id("toast-toggle")
                        .self_start()
                        .text_size(ui_px(11.))
                        .text_color(p.accent_text)
                        .cursor_pointer()
                        .hover(move |style| style.text_color(p.accent))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(toast) = this.toast.as_mut() {
                                toast.expanded = !toast.expanded;
                                if !toast.expanded {
                                    toast.expires_at =
                                        std::time::Instant::now() + Duration::from_millis(3200);
                                }
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }))
                        .child(if expanded { "收起" } else { "展开" }),
                );
            }
            let toast_el = div()
                .id("toast")
                .absolute()
                .top(px(TABBAR_HEIGHT + 8.))
                .right(px(20.))
                .flex()
                .items_start()
                .gap(px(8.))
                .px(px(12.))
                .py(px(9.))
                .w(px(360.))
                .rounded(px(12.))
                .bg(p.surface3)
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .text_color(p.fg)
                .text_size(ui_px(12.))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(body)
                .child(
                    div()
                        .id("toast-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(18.))
                        .rounded_full()
                        .cursor_pointer()
                        .text_color(p.fg_muted)
                        .hover(move |style| style.bg(p.surface3).text_color(p.fg))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.toast = None;
                                cx.notify();
                            }),
                        )
                        .child(Icon::new(IconName::X).with_size(px(11.))),
                );
            root = root.child(toast_el);
        }
        root
    }
}

/// 应用内安装包下载状态。
#[derive(Clone)]
struct UpgradeDownloadState {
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

/// 右上角浮动通知状态。
struct ToastState {
    /// 通知标题。
    title: String,
    /// 通知内容。
    message: String,
    /// 是否展开查看全部。
    expanded: bool,
    /// 自动关闭时间点。
    expires_at: std::time::Instant,
}

/// 通知历史条目。
struct NotificationEntry {
    /// 唯一编号。
    id: u64,
    /// 通知标题。
    title: String,
    /// 通知内容。
    text: String,
    /// 本地时间（HH:MM）。
    time: String,
    /// 是否展开查看全部。
    expanded: bool,
}

/// 通知弹层拖动改尺寸载荷。
#[derive(Clone, Copy)]
struct NotifResize;

/// 通知弹层拖动改尺寸时的空预览。
struct NotifResizePreview;

impl Render for NotifResizePreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// 更新说明的轻量 Markdown 块（标题 / 列表项 / 段落 / 空行）。
enum MarkdownBlock {
    Heading(String),
    Item(String),
    Paragraph(String),
    Blank,
}

/// 解析 GitHub Release 正文：支持 `#` 标题、`-`/`*` 列表与普通段落，去掉常见标记。
fn parse_markdown_blocks(text: &str) -> Vec<MarkdownBlock> {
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
fn strip_markdown(text: &str) -> String {
    text.replace("**", "").replace('`', "").replace("__", "")
}

/// 人类可读的文件大小（B / KB / MB / GB）。
fn human_size(bytes: u64) -> String {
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
fn format_count(count: usize) -> String {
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
fn app_memory_label() -> String {
    let bytes = current_process_memory_bytes();
    let mb = bytes as f64 / (1024. * 1024.);
    if mb >= 10. * 1024. {
        format!("{:.2} G", mb / 1024.)
    } else {
        format!("{mb:.1} M")
    }
}

/// 读取当前进程工作集大小（Windows）。
fn current_process_memory_bytes() -> u64 {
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
const APP_PROCESS_NAME: &str = "OpenStark.exe";

/// 本应用进程及其子进程（WebView2 渲染/GPU 进程、语言服务器等）的内存明细，
/// 返回（进程名 + PID, 工作集 MB），按占用降序。
fn process_memory_snapshot() -> Vec<(String, f32)> {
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
fn local_time_hm() -> String {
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

/// 右键菜单目标。
#[derive(Clone)]
enum ContextMenuKind {
    /// 资源管理器文件/文件夹。
    Tree { path: PathBuf, is_dir: bool },
    /// 资源管理器空白处（作用于工作区根目录）。
    TreeRoot,
    /// 标签页。
    Tab { index: usize },
    /// Git 侧栏更改列表中的文件。
    GitChange { file: String },
}

/// 待确认的切换工作区目标。
#[derive(Clone)]
enum WorkspaceTarget {
    Local(PathBuf),
    Remote(RemoteConnection),
}

/// 右键菜单状态（窗口坐标）。
#[derive(Clone)]
struct ContextMenu {
    kind: ContextMenuKind,
    x: f32,
    y: f32,
}

/// 侧栏拖动调宽载荷。
#[derive(Clone, Copy)]
struct SidebarDrag;

/// 侧栏拖动时的空预览（无跟随元素）。
struct SidebarDragPreview;

impl Render for SidebarDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// 标签拖拽载荷。
#[derive(Clone, Copy)]
struct TabDrag {
    /// 起始下标。
    from: usize,
}

/// 标签拖拽时的跟随预览。
struct TabDragPreview {
    /// 显示文本。
    label: String,
}

impl Render for TabDragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_component::ActiveTheme as _;
        div()
            .px(px(10.))
            .py(px(4.))
            .rounded(px(8.))
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .text_size(ui_px(12.))
            .text_color(cx.theme().foreground)
            .opacity(0.85)
            .child(self.label.clone())
    }
}

enum TabVisual {
    Editor(&'static str),
    Split,
    Preview(PreviewKind, f32),
    Browser,
    Terminal,
    Settings,
    GitCommit,
    Welcome,
}

impl AppShell {
    /// 设置当前 Markdown 标签的显示模式（源码 / 预览 / 分屏）。
    fn set_md_mode(&mut self, mode: MdMode, window: &mut Window, cx: &mut Context<Self>) {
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
    fn adjust_preview_zoom(&mut self, delta: f32, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && let TabContent::Preview { zoom, .. } = &mut tab.content
        {
            *zoom = (*zoom + delta).clamp(0.25, 4.0);
            cx.notify();
        }
    }

    /// 设置当前图片预览的缩放倍数。
    fn set_preview_zoom(&mut self, value: f32, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && let TabContent::Preview { zoom, .. } = &mut tab.content
        {
            *zoom = value.clamp(0.25, 4.0);
            cx.notify();
        }
    }

    /// 切换当前预览的滚动锁定。
    fn toggle_preview_lock(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && let TabContent::Preview { locked, .. } = &mut tab.content
        {
            *locked = !*locked;
            cx.notify();
        }
    }

    /// 设置 HTML 预览是否显示源码（显示源码时隐藏 WebView 子窗口）。
    fn set_preview_show_source(&mut self, value: bool, cx: &mut Context<Self>) {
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
}

impl AppShell {
    /// 同步编辑器滚动位置到当前预览（编辑器首行可见行对应的近似滚动位置）。
    fn sync_editor_to_preview(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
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

/// 数据目录解析：`OPENSTARK_DATA_DIR` 优先；
/// 安装布局（`<install>/bin/OpenStark.exe`）落在 `<install>/data`；
/// 开发运行落在可执行文件同级的 `data/`。
pub fn resolve_data_dir(exe_path: &Path, override_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = override_dir {
        return dir.to_path_buf();
    }
    let exe_dir = exe_path.parent().unwrap_or_else(|| Path::new("."));
    if exe_dir.file_name().and_then(|name| name.to_str()) == Some("bin")
        && let Some(root) = exe_dir.parent()
    {
        return root.join("data");
    }
    exe_dir.join("data")
}

#[cfg(test)]
mod tests {
    use super::{bracket_match_ranges, resolve_data_dir};
    use gpui_component::input::Rope;

    #[test]
    fn bracket_match_finds_pair_for_open_and_close() {
        let rope = Rope::from("fn main() { let x = (1 + 2); }");
        // 光标在 `{` 后（紧邻开括号）
        let open_pos = "fn main() ".len();
        let ranges = bracket_match_ranges(&rope, open_pos);
        assert_eq!(ranges.len(), 2, "ranges={ranges:?}");
        assert_eq!(ranges[0], open_pos..open_pos + 1);
        let close_pos = "fn main() { let x = (1 + 2); ".len();
        assert_eq!(ranges[1], close_pos..close_pos + 1);
        // 光标在 `}` 后（紧邻闭括号）
        let after_close = close_pos + 1;
        let ranges = bracket_match_ranges(&rope, after_close);
        assert_eq!(ranges.len(), 2, "ranges={ranges:?}");
        // 非括号位置无匹配
        assert!(bracket_match_ranges(&rope, 0).is_empty());
        // 未匹配的括号
        let broken = Rope::from("fn main( {");
        assert!(bracket_match_ranges(&broken, "fn main".len() + 1).is_empty());
    }

    #[test]
    fn data_dir_resolves_installed_and_dev_layouts() {
        use std::path::Path;
        let installed = Path::new("C:")
            .join("Apps")
            .join("OpenStark")
            .join("bin")
            .join("OpenStark.exe");
        assert_eq!(
            resolve_data_dir(&installed, None),
            Path::new("C:").join("Apps").join("OpenStark").join("data")
        );
        let dev = Path::new("C:")
            .join("repo")
            .join("target")
            .join("debug")
            .join("OpenStark.exe");
        assert_eq!(
            resolve_data_dir(&dev, None),
            Path::new("C:")
                .join("repo")
                .join("target")
                .join("debug")
                .join("data")
        );
        let override_dir = Path::new("D:").join("stark-data");
        assert_eq!(
            resolve_data_dir(&installed, Some(&override_dir)),
            override_dir
        );
    }
}
