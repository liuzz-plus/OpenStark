//! 应用外壳：沉浸式无标题栏，标签栏即顶栏；左侧 52px 应用工具栏 + 240px 侧栏 +
//! 主区（标签栏 / 编辑区或面板 / 状态栏）。

mod db;
mod editor;
mod git;
mod knowledge;
mod notifications;
mod panels;
mod remote;
mod search;
mod settings;
mod workspace;
pub(crate) use editor::*;
pub use knowledge::KnowledgeState;
use notifications::*;
pub use remote::RemoteTarget;
use settings::{
    SETTINGS_ABOUT, SETTINGS_CATEGORIES, SETTINGS_RECENT, SETTINGS_UPDATES, UpgradeDownloadState,
};
use workspace::{
    ConfirmAction, ConfirmRequest, ContextMenu, ContextMenuKind, InputPrompt, PromptAction,
    SidebarDrag, TabVisual, WorkspaceTarget,
};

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
use crate::db::{DbConnForm, DbConnectionState, DbPanelState};
use crate::knowledge::{KnowledgeBase, Shelf, list_shelves};
use crate::lsp_bridge::{self, LspManager};
use crate::outline::{self, Symbol, SymbolKind};
use crate::preview::PreviewView;
use crate::session::SessionState;
use crate::tasks::{self, Task};
use crate::upgrade::{self, UpgradeCheck, UpgradeState};
use openstark_db::{ConnGroup, CredentialManager, DbConnection, DbType};
use openstark_remote::RemoteConnection;

use crate::remote::{ConnectForm, RemotePanelState, RemoteStatus};
use crate::settings::{Settings, ThemePreference, TypeFontOverride};
use crate::terminal::TerminalView;
use crate::theme::Palette;
use crate::workspace::{QuickOpenItem, Workspace, fuzzy_score};

/// 应用图标（按主题取亮色 / 暗色版本）。
fn app_icon_image(dark: bool) -> gpui::ImageSource {
    const DARK_PNG: &[u8] = include_bytes!("../../../../assets/icons/app-256.png");
    const LIGHT_PNG: &[u8] = include_bytes!("../../../../assets/icons/app-light-256.png");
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
    /// 数据库。
    Database,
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
    fn title(self) -> &'static str {
        match self {
            Panel::Files => "资源管理器",
            Panel::Search => "搜索",
            Panel::Git => "源代码管理",
            Panel::Knowledge => "知识库",
            Panel::Database => "数据库",
            Panel::Remote => "连接",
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
            Panel::Database => IconName::Database,
            Panel::Remote => IconName::Link,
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
    /// 数据库连接标签页（一级标签，每连接一个）。
    Database {
        /// 连接标识。
        connection_id: String,
    },
    /// 欢迎页（未打开文件时的空态）。
    Welcome,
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
    /// 数据库侧栏：连接配置、分组折叠、状态与连接对话框表单。
    db: DbPanelState,
    /// 数据库侧栏搜索框。
    db_search_input: Entity<InputState>,
    /// 连接对话框输入框（按字段拆分为独立 InputState）。
    db_form_name: Entity<InputState>,
    db_form_host: Entity<InputState>,
    db_form_port: Entity<InputState>,
    db_form_user: Entity<InputState>,
    db_form_password: Entity<InputState>,
    db_form_timeout: Entity<InputState>,
    db_form_note: Entity<InputState>,
    db_form_database: Entity<InputState>,
    db_form_schema: Entity<InputState>,
    db_form_service: Entity<InputState>,
    db_form_sid: Entity<InputState>,
    db_form_file: Entity<InputState>,
    db_form_db_index: Entity<InputState>,
    db_form_endpoints: Entity<InputState>,
    db_form_endpoint: Entity<InputState>,
    db_form_region: Entity<InputState>,
    db_form_bucket: Entity<InputState>,
    db_form_access_key: Entity<InputState>,
    db_form_secret: Entity<InputState>,
    db_form_bootstrap: Entity<InputState>,
    db_form_nameserver: Entity<InputState>,
    db_form_vhost: Entity<InputState>,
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
    /// 问题面板按文件折叠的分组（相对路径）。
    problems_collapsed: std::collections::HashSet<String>,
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
        let db_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("搜索连接 / 主机 / 类型 / 分组")
                .clean_on_escape()
        });
        let db_form_input =
            |window: &mut Window, cx: &mut Context<AppShell>, placeholder: &'static str| {
                cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
            };
        let db_form_name = db_form_input(window, cx, "如 order-mysql");
        let db_form_host = db_form_input(window, cx, "10.0.1.31 或 host.example.com");
        let db_form_port = db_form_input(window, cx, "3306");
        let db_form_user = db_form_input(window, cx, "root / postgres / system");
        let db_form_password = db_form_input(window, cx, "密码");
        let db_form_timeout = db_form_input(window, cx, "10");
        let db_form_note = db_form_input(window, cx, "可选");
        let db_form_database = db_form_input(window, cx, "order_db");
        let db_form_schema = db_form_input(window, cx, "public");
        let db_form_service = db_form_input(window, cx, "ORCL");
        let db_form_sid = db_form_input(window, cx, "ORCL");
        let db_form_file = db_form_input(window, cx, "选择 SQLite / DuckDB 数据库文件");
        let db_form_db_index = db_form_input(window, cx, "0");
        let db_form_endpoints = db_form_input(window, cx, "http://10.0.1.81:2379");
        let db_form_endpoint = db_form_input(window, cx, "https://s3.internal.example.com");
        let db_form_region = db_form_input(window, cx, "cn-north-1");
        let db_form_bucket = db_form_input(window, cx, "acme-assets");
        let db_form_access_key = db_form_input(window, cx, "Access Key ID");
        let db_form_secret = db_form_input(window, cx, "Secret Access Key");
        let db_form_bootstrap = db_form_input(window, cx, "10.0.1.61:9092,10.0.1.62:9092");
        let db_form_nameserver = db_form_input(window, cx, "10.0.1.51:9876");
        let db_form_vhost = db_form_input(window, cx, "/");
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
        let db = DbPanelState::load(data_dir.as_deref());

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
            db,
            db_search_input,
            db_form_name,
            db_form_host,
            db_form_port,
            db_form_user,
            db_form_password,
            db_form_timeout,
            db_form_note,
            db_form_database,
            db_form_schema,
            db_form_service,
            db_form_sid,
            db_form_file,
            db_form_db_index,
            db_form_endpoints,
            db_form_endpoint,
            db_form_region,
            db_form_bucket,
            db_form_access_key,
            db_form_secret,
            db_form_bootstrap,
            db_form_nameserver,
            db_form_vhost,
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
            problems_collapsed: std::collections::HashSet::new(),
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
        // 退出时回收后台 tokio runtime（未启动过数据库 / 连接模块时为空操作）。
        cx.on_app_quit(|_this, _cx| {
            crate::tokio_rt::shutdown(std::time::Duration::from_secs(2));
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
            && self.db.form.is_none()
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
        self.subscribe_git_inputs(window, cx);
        self.subscribe_db_inputs(cx);
        self.subscribe_knowledge_inputs(cx);
        self.subscribe_settings_inputs(cx);
        self.subscribe_search_inputs(window, cx);
    }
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
                    TabContent::Database { .. } => TabVisual::Database,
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
                        // v2 编辑器无头部工具行：普通编辑器直接显示代码区；Markdown 仅保留副栏模式切换。
                        let mut header_row: Option<gpui::Div> = if is_markdown {
                            Some(
                                h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .h(px(32.))
                                    .px(px(14.))
                                    .flex_shrink_0()
                                    .overflow_hidden()
                                    .border_b_1()
                                    .border_color(p.border.opacity(0.7))
                                    .child(div().flex_1().min_w(px(0.)).child(breadcrumb)),
                            )
                        } else {
                            None
                        };
                        if is_markdown {
                            header_row = header_row.map(|row| {
                                row.child(
                                    h_flex()
                                        .id("md-mode-switch")
                                        .flex_shrink_0()
                                        .gap(px(2.))
                                        .p(px(2.))
                                        .rounded(px(7.))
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
                            });
                        }
                        let _ = active;
                        let find_bar = self.render_find_bar(p, window, cx);
                        let mut page = div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.))
                            .when_some(header_row, |this, row| this.child(row))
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
                                    p,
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
                                    .h(px(32.))
                                    .px(px(14.))
                                    .flex_shrink_0()
                                    .items_center()
                                    .border_b_1()
                                    .border_color(p.border.opacity(0.7))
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
                                                            .rounded(px(5.))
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
                                                    .child(editor_element(&left, &self.settings, tab_path.as_deref(), &self.available_mono_fonts, &default_mono_font(cx), p)),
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
                                                            .rounded(px(5.))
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
                                                    .child(editor_element(&right, &self.settings, tab_path.as_deref(), &self.available_mono_fonts, &default_mono_font(cx), p)),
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
                                                        .rounded(px(5.))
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
                                        .rounded(px(5.))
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
                                            .rounded(px(7.))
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
                                        .rounded(px(5.))
                                        .cursor_pointer()
                                        .hover(move |style| style.bg(p.hover))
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
                                        .rounded(px(5.))
                                        .when(preview_locked, |this| {
                                            this.bg(p.tint).text_color(p.accent_text)
                                        })
                                        .when(!preview_locked, |this| this.text_color(p.fg2))
                                        .cursor_pointer()
                                        .hover(move |style| style.bg(p.hover))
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
                                            .rounded(px(5.))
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
                                    .rounded(px(5.))
                                    .bg(p.surface)
                                    .border_1()
                                    .border_color(p.border)
                                    .text_size(ui_px(12.))
                                    .text_color(p.fg)
                                    .cursor_pointer()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .hover(move |style| style.bg(p.hover))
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
                            .rounded(px(5.))
                            .cursor_pointer()
                            .text_size(ui_px(12.))
                            .when(selected, |this| this.bg(p.row_selected).text_color(p.fg))
                            .hover(move |style| style.bg(p.hover))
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
                                    .rounded(px(5.))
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
                                    .rounded(px(5.))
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
            TabVisual::Database => {
                let connection_id = self
                    .tabs
                    .get(active)
                    .and_then(|tab| match &tab.content {
                        TabContent::Database { connection_id } => Some(connection_id.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.render_db_workspace(p, &connection_id, cx))
                    .into_any_element()
            }
            TabVisual::Welcome => div()
                .flex_1()
                .min_h(px(0.))
                .child(self.render_welcome(p, cx))
                .into_any_element(),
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
        // 应用内存占用
        let memory_label = app_memory_label();
        let remote_label = match self.remote.status() {
            RemoteStatus::Local => String::new(),
            RemoteStatus::Connecting(name) => format!("连接中 · {name}"),
            RemoteStatus::Connected(label) => label,
        };
        // LSP 短名与状态（当前文件语言对应的语言服务器；内置高亮无服务器时显示「内置」）。
        let new_language_kind = match tab_visual {
            TabVisual::Editor(_) => self.tabs.get(active).and_then(|tab| match &tab.content {
                TabContent::Editor { language, .. } => Some(*language),
                TabContent::SplitEditor { left_language, .. } => Some(*left_language),
                _ => None,
            }),
            _ => None,
        };
        let lsp_server = new_language_kind.and_then(lsp_bridge::language_to_server);
        let (lsp_short, lsp_dot, lsp_running) = match lsp_server {
            Some(kind) => {
                let running = self.lsp.has_server(kind);
                let failure = self.lsp.failure(kind);
                let dot = if running {
                    p.success
                } else if failure.is_some() {
                    p.danger
                } else {
                    p.fg_muted
                };
                let short = kind
                    .display_name()
                    .split_whitespace()
                    .next()
                    .unwrap_or(kind.display_name())
                    .to_owned();
                (short, dot, Some(running))
            }
            None => {
                if new_language_kind.is_some() {
                    ("内置".to_owned(), p.success, None)
                } else {
                    (String::new(), p.fg_muted, None)
                }
            }
        };
        // 当前标签的自动换行开关（仅编辑器标签）
        let wrap_on = self
            .tabs
            .get(active)
            .map(|tab| tab.effective_word_wrap(self.settings.editor.word_wrap))
            .unwrap_or(false);
        let show_wrap = matches!(tab_visual, TabVisual::Editor(_) | TabVisual::Split);
        // 光标行列（仅编辑器标签）
        let cursor_pos: Option<(usize, usize)> = self.active_editor_entity().map(|state| {
            let state = state.read(cx);
            let offset = state.cursor();
            let point = gpui_component::RopeExt::offset_to_point(state.text(), offset);
            (point.row + 1, point.column + 1)
        });

        let status_bar = h_flex()
            .h(px(STATUS_HEIGHT))
            .flex_shrink_0()
            .gap(px(2.))
            .items_center()
            .px(px(12.))
            .pb(px(4.))
            .border_t_1()
            .border_color(p.border)
            .text_color(p.fg2)
            .text_size(ui_px(11.))
            .child(
                div()
                    .id("status-diagnostics")
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .h(px(20.))
                    .px(px(6.))
                    .rounded(px(3.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.panel = Panel::Problems;
                        this.side_open = true;
                        cx.notify();
                    }))
                    .child(
                        Icon::new(IconName::CircleAlert)
                            .with_size(px(12.))
                            .text_color(p.fg_muted),
                    )
                    .when(diagnostic_counts.0 > 0, |this| {
                        this.child(
                            div()
                                .text_color(p.danger)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{} 错误", diagnostic_counts.0)),
                        )
                    })
                    .when(diagnostic_counts.1 > 0, |this| {
                        this.child(
                            div()
                                .text_color(p.warn)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{} 警告", diagnostic_counts.1)),
                        )
                    })
                    .when(
                        diagnostic_counts.0 == 0 && diagnostic_counts.1 == 0,
                        |this| this.child("0 问题"),
                    ),
            )
            .child(div().flex_1())
            .when(tab_dirty, |this| {
                this.child(div().h(px(20.)).flex().items_center().child("未保存"))
            })
            .when(!remote_label.is_empty(), |this| {
                this.child(div().h(px(20.)).flex().items_center().child(remote_label))
            })
            .when(show_wrap, |this| {
                this.child(
                    div()
                        .id("status-word-wrap")
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .h(px(20.))
                        .px(px(6.))
                        .rounded(px(3.))
                        .cursor_pointer()
                        .when(wrap_on, |this| {
                            this.bg(p.tint)
                                .text_color(p.accent_text)
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .hover(move |style| style.bg(p.hover).text_color(p.fg))
                        .tooltip(move |window, cx| {
                            Tooltip::new("自动换行（仅当前文件）").build(window, cx)
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_word_wrap(window, cx);
                        }))
                        .child(Icon::new(IconName::TextWrap).with_size(px(13.)))
                        .child("自动换行"),
                )
            })
            .when(!lsp_short.is_empty(), |this| {
                this.child(
                    div()
                        .id("status-lsp")
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .h(px(20.))
                        .px(px(6.))
                        .rounded(px(3.))
                        .child(
                            Icon::new(IconName::Code)
                                .with_size(px(12.))
                                .text_color(p.fg_muted),
                        )
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(ui_px(11.))
                                .max_w(px(120.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(lsp_short),
                        )
                        .child(div().size(px(6.)).rounded_full().bg(lsp_dot)),
                )
            })
            .when_some(lsp_server.zip(lsp_running), |this, (kind, running)| {
                this.child(
                    div()
                        .id("status-lsp-toggle")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(20.))
                        .rounded(px(3.))
                        .cursor_pointer()
                        .text_color(p.fg_muted)
                        .hover(move |style| style.bg(p.hover).text_color(p.accent_text))
                        .tooltip(move |window, cx| {
                            let tip = if running {
                                format!("停止 {}", kind.display_name())
                            } else {
                                format!("启动 {}", kind.display_name())
                            };
                            Tooltip::new(tip).build(window, cx)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_status_lsp(kind, cx);
                        }))
                        .child(
                            Icon::new(if running {
                                IconName::Square
                            } else {
                                IconName::Play
                            })
                            .with_size(px(12.)),
                        ),
                )
            })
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
                    "LF · Linux/macOS".to_owned()
                },
                2,
                p,
                cx,
            ))
            .when_some(cursor_pos, |this, (line, col)| {
                this.child(
                    div()
                        .h(px(20.))
                        .flex()
                        .items_center()
                        .px(px(6.))
                        .child(format!("行 {line}，列 {col}")),
                )
            })
            .child(
                div()
                    .id("status-memory")
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(6.))
                    .rounded(px(3.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(p.hover).text_color(p.fg))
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
                    .child(
                        Icon::new(IconName::Database)
                            .with_size(px(12.))
                            .text_color(p.fg_muted),
                    )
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
                this.handle_toggle_sidebar(window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleFocusMode, window, cx| {
                this.handle_toggle_focus_mode(window, cx)
            }))
            .on_action(cx.listener(|this, _: &CommandPalette, window, cx| {
                this.handle_command_palette(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &QuickOpen, window, cx| this.handle_quick_open(window, cx)),
            )
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.open_settings_tab(cx)))
            .on_action(cx.listener(|this, _: &GitCommitWindow, _, cx| this.open_git_commit(cx)))
            .on_action(cx.listener(|this, _: &OpenFolder, _, cx| this.prompt_open_folder(cx)))
            .on_action(cx.listener(|this, _: &NewFile, _, cx| this.handle_new_file(cx)))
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
                    this.drag_notif_resize(event, cx);
                },
            ))
            .on_drag_move::<SidebarDrag>(cx.listener(
                |this, event: &gpui::DragMoveEvent<SidebarDrag>, _, cx| {
                    this.drag_sidebar_resize(event, cx);
                },
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.dismiss_floating_layers(event, cx);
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
        if let Some(list) = self.render_font_dropdown(p, window, cx) {
            root = root.child(list);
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

        if let Some(popup) = self.render_references_popup(p, cx) {
            root = root.child(popup);
        }

        if self.remote.form.is_some() {
            let dialog = self.render_connect_dialog(p, cx);
            root = root.child(dialog);
        }
        if self.db.form.is_some() {
            let dialog = self.render_db_conn_dialog(p, cx);
            root = root.child(dialog);
        }

        if self.git.rebase_todos.is_some() {
            let dialog = self.render_rebase_dialog(p, cx);
            root = root.child(dialog);
        }

        if let Some(prompt_el) = self.render_prompt_dialog(p, cx) {
            root = root.child(prompt_el);
        }

        if self.workspace_switch.is_some() {
            let dialog = self.render_workspace_switch_dialog(p, cx);
            root = root.child(dialog);
        }

        if let Some(request) = self.confirm.clone() {
            root = root.child(self.render_confirm_dialog(request, p, cx));
        }
        if let Some(toast_el) = self.render_toast(p, cx) {
            root = root.child(toast_el);
        }
        root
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
