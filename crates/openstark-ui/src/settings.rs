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
    /// 固定深色。
    #[default]
    Dark,
    /// 固定亮色。
    Light,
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
    pub const ALL: [ThemePreference; 3] = [Self::Dark, Self::Light, Self::System];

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
    /// 字号（px）。
    pub font_size: f32,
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
            font_size: 13.0,
            tab_size: 4,
            word_wrap: false,
            auto_close_brackets: true,
            smart_indent: true,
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
    pub lsp: LspSettings,
}

/// 外观设置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppearanceSettings {
    /// 主题偏好。
    pub theme: ThemePreference,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::Dark,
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
            lsp: LspSettings::default(),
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
        assert_eq!(parsed.appearance.theme, ThemePreference::Dark);
        assert_eq!(parsed.editor.tab_size, 4);
        assert_eq!(parsed.editor.font_size, 13.0);
    }

    #[test]
    fn partial_toml_uses_defaults_and_migrates() {
        let text = r#"
schemaVersion = 0

[appearance]
theme = "light"

[editor]
tabSize = 2
fontSize = 15.0
"#;
        let parsed = Settings::from_toml(text).unwrap();
        assert_eq!(parsed.schema_version, SCHEMA_VERSION);
        assert_eq!(parsed.appearance.theme, ThemePreference::Light);
        assert_eq!(parsed.editor.tab_size, 2);
        assert_eq!(parsed.editor.font_size, 15.0);
        assert!(parsed.editor.auto_close_brackets);
        assert!(parsed.terminal.shell.is_empty());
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
