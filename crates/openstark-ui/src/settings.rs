//! 应用设置：`data/config/settings.toml`，带 `schemaVersion` 启动迁移。
//!
//! 设置项改动后立即生效并写回文件；字段缺失时使用默认值。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 当前配置 schema 版本。
pub const SCHEMA_VERSION: u32 = 1;

/// 主题取色方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    /// 固定亮色（默认）。
    #[default]
    Light,
    /// 固定深色。
    Dark,
    /// 跟随系统。
    System,
}

impl ThemePreference {
    /// 显示名。
    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "深色",
            Self::Light => "亮色",
            Self::System => "跟随系统",
        }
    }

    /// 全部取值。
    pub const ALL: [ThemePreference; 3] = [Self::Light, Self::Dark, Self::System];

    /// 是否解析为深色（`system_dark` 为系统当前外观）。
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => system_dark,
        }
    }
}

/// 编辑器设置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EditorSettings {
    /// 编辑器等宽字体家族（空表示使用内置默认 JetBrains Mono → Consolas 回退）。
    pub font_family: String,
    /// 字号（px）。
    pub font_size: f32,
    /// 行高倍数（相对字号）。
    pub line_height: f32,
    /// 按文件类型的字体覆盖（扩展名 → 覆盖项，扩展名不带点）。
    pub type_overrides: Vec<TypeFontOverride>,
    /// 缩进宽度。
    pub tab_size: usize,
    /// 自动换行。
    pub word_wrap: bool,
    /// 括号自动闭合。
    pub auto_close_brackets: bool,
    /// 回车智能缩进。
    pub smart_indent: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_family: String::new(),
            font_size: 13.0,
            line_height: 1.6154,
            type_overrides: Vec::new(),
            tab_size: 4,
            word_wrap: false,
            auto_close_brackets: true,
            smart_indent: true,
        }
    }
}

/// 单一文件类型的字体覆盖。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct TypeFontOverride {
    /// 扩展名，不含前导点（如 `md`、`log`、`sql`）。
    pub extension: String,
    /// 字体家族（空表示继承全局）。
    pub font_family: String,
    /// 字号（0 表示继承全局）。
    pub font_size: f32,
    /// 行高倍数（0 表示继承全局）。
    pub line_height: f32,
}

impl TypeFontOverride {
    /// 该扩展名下生效的字号。
    pub fn size_for(&self, global: f32) -> f32 {
        if self.font_size > 0. {
            self.font_size
        } else {
            global
        }
    }

    /// 该扩展名下生效的行高倍数。
    pub fn line_height_for(&self, global: f32) -> f32 {
        if self.line_height > 0. {
            self.line_height
        } else {
            global
        }
    }

    /// 该扩展名下生效的字体家族。
    pub fn family_for<'a>(&'a self, global: &'a str) -> &'a str {
        if self.font_family.is_empty() {
            global
        } else {
            &self.font_family
        }
    }
}

/// 终端设置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalSettings {
    /// shell 可执行文件；空表示自动探测。
    pub shell: String,
}

/// 语言服务器路径覆盖（空表示自动探测本机环境）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct LspSettings {
    /// jdtls 可执行文件。
    pub jdtls: String,
    /// typescript-language-server。
    pub typescript: String,
    /// vscode-html-language-server。
    pub html: String,
    /// vscode-css-language-server。
    pub css: String,
    /// vscode-json-language-server。
    pub json: String,
}

impl LspSettings {
    /// 按服务器种类读取覆盖路径。
    pub fn get(&self, kind: openstark_lsp::ServerKind) -> Option<&str> {
        let value = match kind {
            openstark_lsp::ServerKind::Jdtls => &self.jdtls,
            openstark_lsp::ServerKind::TypeScript => &self.typescript,
            openstark_lsp::ServerKind::Html => &self.html,
            openstark_lsp::ServerKind::Css => &self.css,
            openstark_lsp::ServerKind::Json => &self.json,
        };
        (!value.trim().is_empty()).then_some(value.as_str())
    }

    /// 按服务器种类获取可变字段。
    pub fn get_mut(&mut self, kind: openstark_lsp::ServerKind) -> &mut String {
        match kind {
            openstark_lsp::ServerKind::Jdtls => &mut self.jdtls,
            openstark_lsp::ServerKind::TypeScript => &mut self.typescript,
            openstark_lsp::ServerKind::Html => &mut self.html,
            openstark_lsp::ServerKind::Css => &mut self.css,
            openstark_lsp::ServerKind::Json => &mut self.json,
        }
    }
}

/// 快捷键设置：动作标识 -> 按键串（如 `ctrl-shift-p`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ShortcutSettings {
    /// 保存。
    pub save: String,
    /// 关闭标签。
    pub close_tab: String,
    /// 下一个标签。
    pub next_tab: String,
    /// 上一个标签。
    pub prev_tab: String,
    /// 切换侧栏。
    pub toggle_sidebar: String,
    /// 命令面板。
    pub command_palette: String,
    /// 快速打开。
    pub quick_open: String,
    /// 打开设置。
    pub open_settings: String,
    /// Git 提交窗口。
    pub git_commit: String,
    /// 专注模式。
    pub toggle_focus_mode: String,
    /// 新建文件。
    pub new_file: String,
    /// 打开文件夹。
    pub open_folder: String,
    /// 新建终端。
    pub new_terminal: String,
    /// 查找引用。
    pub find_references: String,
    /// 格式化文档。
    pub format_document: String,
    /// 重命名符号。
    pub rename_symbol: String,
}

impl Default for ShortcutSettings {
    fn default() -> Self {
        Self {
            save: "ctrl-s".into(),
            close_tab: "ctrl-w".into(),
            next_tab: "ctrl-tab".into(),
            prev_tab: "ctrl-shift-tab".into(),
            toggle_sidebar: "ctrl-b".into(),
            command_palette: "ctrl-shift-p".into(),
            quick_open: "ctrl-p".into(),
            open_settings: "ctrl-,".into(),
            git_commit: "ctrl-shift-k".into(),
            toggle_focus_mode: "ctrl-shift-f".into(),
            new_file: "ctrl-n".into(),
            open_folder: "ctrl-o".into(),
            new_terminal: "ctrl-shift-backtick".into(),
            find_references: "shift-f12".into(),
            format_document: "ctrl-alt-l".into(),
            rename_symbol: "shift-f6".into(),
        }
    }
}

/// 可在设置中改键的全局动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutAction {
    /// 保存。
    Save,
    /// 关闭标签。
    CloseTab,
    /// 下一个标签。
    NextTab,
    /// 上一个标签。
    PrevTab,
    /// 切换侧栏。
    ToggleSidebar,
    /// 命令面板。
    CommandPalette,
    /// 快速打开。
    QuickOpen,
    /// 打开设置。
    OpenSettings,
    /// Git 提交窗口。
    GitCommit,
    /// 专注模式。
    ToggleFocusMode,
    /// 新建文件。
    NewFile,
    /// 打开文件夹。
    OpenFolder,
    /// 新建终端。
    NewTerminal,
    /// 查找引用。
    FindReferences,
    /// 格式化文档。
    FormatDocument,
    /// 重命名符号。
    RenameSymbol,
}

impl ShortcutAction {
    /// 全部可配置动作（设置页展示顺序）。
    pub const ALL: [ShortcutAction; 16] = [
        ShortcutAction::Save,
        ShortcutAction::CloseTab,
        ShortcutAction::NextTab,
        ShortcutAction::PrevTab,
        ShortcutAction::ToggleSidebar,
        ShortcutAction::CommandPalette,
        ShortcutAction::QuickOpen,
        ShortcutAction::OpenSettings,
        ShortcutAction::GitCommit,
        ShortcutAction::ToggleFocusMode,
        ShortcutAction::NewFile,
        ShortcutAction::OpenFolder,
        ShortcutAction::NewTerminal,
        ShortcutAction::FindReferences,
        ShortcutAction::FormatDocument,
        ShortcutAction::RenameSymbol,
    ];

    /// 显示名。
    pub fn label(self) -> &'static str {
        match self {
            ShortcutAction::Save => "保存",
            ShortcutAction::CloseTab => "关闭标签",
            ShortcutAction::NextTab => "下一个标签",
            ShortcutAction::PrevTab => "上一个标签",
            ShortcutAction::ToggleSidebar => "切换侧栏",
            ShortcutAction::CommandPalette => "命令面板",
            ShortcutAction::QuickOpen => "快速打开",
            ShortcutAction::OpenSettings => "打开设置",
            ShortcutAction::GitCommit => "Git 提交窗口",
            ShortcutAction::ToggleFocusMode => "专注模式",
            ShortcutAction::NewFile => "新建文件",
            ShortcutAction::OpenFolder => "打开文件夹",
            ShortcutAction::NewTerminal => "新建终端",
            ShortcutAction::FindReferences => "查找引用",
            ShortcutAction::FormatDocument => "格式化文档",
            ShortcutAction::RenameSymbol => "重命名符号",
        }
    }
}

impl ShortcutSettings {
    /// 读取动作的按键串。
    pub fn get(&self, action: ShortcutAction) -> &str {
        match action {
            ShortcutAction::Save => &self.save,
            ShortcutAction::CloseTab => &self.close_tab,
            ShortcutAction::NextTab => &self.next_tab,
            ShortcutAction::PrevTab => &self.prev_tab,
            ShortcutAction::ToggleSidebar => &self.toggle_sidebar,
            ShortcutAction::CommandPalette => &self.command_palette,
            ShortcutAction::QuickOpen => &self.quick_open,
            ShortcutAction::OpenSettings => &self.open_settings,
            ShortcutAction::GitCommit => &self.git_commit,
            ShortcutAction::ToggleFocusMode => &self.toggle_focus_mode,
            ShortcutAction::NewFile => &self.new_file,
            ShortcutAction::OpenFolder => &self.open_folder,
            ShortcutAction::NewTerminal => &self.new_terminal,
            ShortcutAction::FindReferences => &self.find_references,
            ShortcutAction::FormatDocument => &self.format_document,
            ShortcutAction::RenameSymbol => &self.rename_symbol,
        }
    }

    /// 修改动作的按键串。
    pub fn get_mut(&mut self, action: ShortcutAction) -> &mut String {
        match action {
            ShortcutAction::Save => &mut self.save,
            ShortcutAction::CloseTab => &mut self.close_tab,
            ShortcutAction::NextTab => &mut self.next_tab,
            ShortcutAction::PrevTab => &mut self.prev_tab,
            ShortcutAction::ToggleSidebar => &mut self.toggle_sidebar,
            ShortcutAction::CommandPalette => &mut self.command_palette,
            ShortcutAction::QuickOpen => &mut self.quick_open,
            ShortcutAction::OpenSettings => &mut self.open_settings,
            ShortcutAction::GitCommit => &mut self.git_commit,
            ShortcutAction::ToggleFocusMode => &mut self.toggle_focus_mode,
            ShortcutAction::NewFile => &mut self.new_file,
            ShortcutAction::OpenFolder => &mut self.open_folder,
            ShortcutAction::NewTerminal => &mut self.new_terminal,
            ShortcutAction::FindReferences => &mut self.find_references,
            ShortcutAction::FormatDocument => &mut self.format_document,
            ShortcutAction::RenameSymbol => &mut self.rename_symbol,
        }
    }
}

/// 知识库设置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KnowledgeSettings {
    /// 上次备份知识库目录。
    pub last_backup: String,
    /// 上次备份时间（Unix 秒，0 表示从未备份）。
    pub last_backup_at: i64,
}

/// 应用设置根结构。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// 配置 schema 版本。
    pub schema_version: u32,
    /// 外观。
    pub appearance: AppearanceSettings,
    /// 编辑器。
    pub editor: EditorSettings,
    /// 终端。
    pub terminal: TerminalSettings,
    /// 语言服务器。
    /// 知识库。
    pub knowledge: KnowledgeSettings,
    pub lsp: LspSettings,
    /// 快捷键。
    pub shortcuts: ShortcutSettings,
}

/// 外观设置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppearanceSettings {
    /// 主题偏好。
    pub theme: ThemePreference,
    /// 资源管理器树每级缩进（px）。
    pub explorer_indent: f32,
    /// 资源管理器树行最小高度（px）。
    pub explorer_row_height: f32,
    /// 侧栏宽度（px）。
    pub sidebar_width: f32,
    /// 界面字体家族（空表示系统默认）。
    pub ui_font_family: String,
    /// 界面字号（px）。
    pub ui_font_size: f32,
    /// 界面行高倍数。
    pub ui_line_height: f32,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::Light,
            ui_font_family: String::new(),
            ui_font_size: 13.0,
            ui_line_height: 1.5,
            explorer_indent: 12.0,
            explorer_row_height: 22.0,
            sidebar_width: 240.0,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            appearance: AppearanceSettings::default(),
            editor: EditorSettings::default(),
            terminal: TerminalSettings::default(),
            knowledge: KnowledgeSettings::default(),
            lsp: LspSettings::default(),
            shortcuts: ShortcutSettings::default(),
        }
    }
}

impl Settings {
    /// 从 `data/` 目录加载配置；文件不存在或解析失败时返回默认值。
    pub fn load(data_dir: &Path) -> Self {
        let path = Self::config_path(data_dir);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        Self::from_toml(&text).unwrap_or_default()
    }

    /// 从 TOML 文本解析并执行版本迁移。
    pub fn from_toml(text: &str) -> anyhow::Result<Self> {
        let mut settings: Settings = toml::from_str(text)?;
        settings.migrate();
        Ok(settings)
    }

    /// 执行 schema 迁移。
    pub fn migrate(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = SCHEMA_VERSION;
        }
    }

    /// 配置文件路径：`<data>/config/settings.toml`。
    pub fn config_path(data_dir: &Path) -> PathBuf {
        data_dir.join("config").join("settings.toml")
    }

    /// 保存到 `data/config/settings.toml`。
    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        let path = Self::config_path(data_dir);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self)?;
        std::fs::write(path, text)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{SCHEMA_VERSION, Settings, ThemePreference};

    #[test]
    fn default_settings_round_trip_through_toml() {
        let settings = Settings::default();
        let text = toml::to_string_pretty(&settings).unwrap();
        let parsed = Settings::from_toml(&text).unwrap();
        assert_eq!(parsed.schema_version, SCHEMA_VERSION);
        assert_eq!(parsed.appearance.theme, ThemePreference::Light);
        assert_eq!(parsed.editor.tab_size, 4);
        assert_eq!(parsed.editor.font_size, 13.0);
    }

    #[test]
    fn partial_toml_uses_defaults_and_migrates() {
        let text = r#"
schemaVersion = 0

[appearance]
theme = "dark"

[editor]
tabSize = 2
fontSize = 15.0
"#;
        let parsed = Settings::from_toml(text).unwrap();
        assert_eq!(parsed.schema_version, SCHEMA_VERSION);
        assert_eq!(parsed.appearance.theme, ThemePreference::Dark);
        assert_eq!(parsed.editor.tab_size, 2);
        assert_eq!(parsed.editor.font_size, 15.0);
        assert!(parsed.editor.auto_close_brackets);
        assert!(parsed.terminal.shell.is_empty());
    }

    #[test]
    fn shortcuts_round_trip_and_customize() {
        let mut settings = Settings::default();
        assert_eq!(settings.shortcuts.save, "ctrl-s");
        settings.shortcuts.save = "ctrl-shift-s".into();
        let text = toml::to_string_pretty(&settings).unwrap();
        let parsed = Settings::from_toml(&text).unwrap();
        assert_eq!(parsed.shortcuts.save, "ctrl-shift-s");
        assert_eq!(parsed.shortcuts.command_palette, "ctrl-shift-p");
        assert_eq!(
            settings.shortcuts.get(super::ShortcutAction::Save),
            "ctrl-shift-s"
        );
    }

    #[test]
    fn theme_preference_resolves_against_system() {
        assert!(ThemePreference::Dark.is_dark(false));
        assert!(!ThemePreference::Light.is_dark(true));
        assert!(ThemePreference::System.is_dark(true));
        assert!(!ThemePreference::System.is_dark(false));
    }

    #[test]
    fn save_and_load_from_data_dir() {
        let dir = std::env::temp_dir().join(format!("openstark-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut settings = Settings::default();
        settings.appearance.theme = ThemePreference::Light;
        settings.editor.tab_size = 2;
        settings.save(&dir).unwrap();
        let loaded = Settings::load(&dir);
        assert_eq!(loaded.appearance.theme, ThemePreference::Light);
        assert_eq!(loaded.editor.tab_size, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
