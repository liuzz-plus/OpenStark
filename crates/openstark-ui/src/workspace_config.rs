//! 工作区级配置：`<工作区>/.openstark/workspace.toml` 与 `state.toml`。
//!
//! - `workspace.toml`：项目配置，可入库；字段非空时覆盖全局设置。
//! - `state.toml`：本机状态（展开的目录、每文件字符集记忆），不进版本库。
//!
//! `.openstark/` 与 `.idea`、`.vscode` 同属工具私有目录，已被文件树、搜索与快速打开忽略。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::settings::LspSettings;

/// 工作区私有目录名。
pub const WORKSPACE_DIR: &str = ".openstark";

/// 项目配置文件（可入库）。
pub const WORKSPACE_CONFIG_FILE: &str = "workspace.toml";

/// 本机状态文件（不提交）。
pub const WORKSPACE_STATE_FILE: &str = "state.toml";

/// 工作区私有目录路径。
pub fn dir(root: &Path) -> PathBuf {
    root.join(WORKSPACE_DIR)
}

/// 项目配置文件路径。
pub fn config_path(root: &Path) -> PathBuf {
    dir(root).join(WORKSPACE_CONFIG_FILE)
}

/// 本机状态文件路径。
pub fn state_path(root: &Path) -> PathBuf {
    dir(root).join(WORKSPACE_STATE_FILE)
}

/// 工作区项目配置：字段为空/None 时沿用全局设置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkspaceConfig {
    /// 语言服务器路径覆盖（空项沿用全局）。
    pub lsp: LspSettings,
    /// 终端 shell（空沿用全局自动探测）。
    pub terminal_shell: String,
    /// 搜索包含 glob（空沿用搜索面板输入）。
    pub search_include: Vec<String>,
    /// 搜索排除 glob（非空时追加到搜索面板排除项）。
    pub search_exclude: Vec<String>,
    /// 缩进宽度（0 沿用全局默认）。
    pub tab_size: usize,
    /// 新建文件的默认字符集（空表示 UTF-8）。
    pub encoding: String,
    /// 新建文件的默认换行符（空表示 LF）。
    pub eol: String,
}

impl WorkspaceConfig {
    /// 读取工作区项目配置；文件不存在或解析失败时返回空配置（不阻断打开）。
    pub fn load(root: &Path) -> Self {
        std::fs::read_to_string(config_path(root))
            .ok()
            .and_then(|text| Self::from_toml(&text).ok())
            .unwrap_or_default()
    }

    /// 从 TOML 文本解析。
    pub fn from_toml(text: &str) -> anyhow::Result<Self> {
        Ok(toml::from_str(text)?)
    }

    /// 是否存在项目配置文件。
    pub fn exists(root: &Path) -> bool {
        config_path(root).is_file()
    }

    /// 合并后的 LSP 覆盖：工作区非空项优先，其余沿用全局。
    pub fn merged_lsp(&self, global: &LspSettings) -> LspSettings {
        let pick = |workspace: &str, global: &str| -> String {
            if workspace.trim().is_empty() {
                global.to_owned()
            } else {
                workspace.to_owned()
            }
        };
        LspSettings {
            jdtls: pick(&self.lsp.jdtls, &global.jdtls),
            typescript: pick(&self.lsp.typescript, &global.typescript),
            html: pick(&self.lsp.html, &global.html),
            css: pick(&self.lsp.css, &global.css),
            json: pick(&self.lsp.json, &global.json),
        }
    }
}

/// 工作区本机状态（不提交）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkspaceState {
    /// 展开的目录（相对工作区根的路径，正斜杠）。
    pub expanded_dirs: Vec<String>,
    /// 按文件的字符集记忆（相对路径 → 字符集）。
    pub file_encodings: BTreeMap<String, String>,
}

impl WorkspaceState {
    /// 读取工作区状态；不存在或损坏时返回空状态。
    pub fn load(root: &Path) -> Self {
        std::fs::read_to_string(state_path(root))
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// 保存到 `<工作区>/.openstark/state.toml`。
    pub fn save(&self, root: &Path) -> anyhow::Result<()> {
        let path = state_path(root);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, toml::to_string_pretty(self)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openstark_lsp::ServerKind;

    #[test]
    fn config_merges_lsp_overrides() {
        let workspace = WorkspaceConfig {
            lsp: LspSettings {
                jdtls: "/opt/jdtls".into(),
                typescript: String::new(),
                ..Default::default()
            },
            tab_size: 2,
            ..Default::default()
        };
        let global = LspSettings {
            jdtls: "/global/jdtls".into(),
            typescript: "/global/ts".into(),
            ..Default::default()
        };
        let merged = workspace.merged_lsp(&global);
        assert_eq!(merged.get(ServerKind::Jdtls), Some("/opt/jdtls"));
        assert_eq!(merged.get(ServerKind::TypeScript), Some("/global/ts"));
    }

    #[test]
    fn state_roundtrip_keeps_relative_keys() {
        let root = std::env::temp_dir().join("openstark-ws-state-test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut state = WorkspaceState::default();
        state.expanded_dirs.push("src".into());
        state
            .file_encodings
            .insert("docs/gbk-sample.txt".into(), "GBK".into());
        state.save(&root).unwrap();
        let loaded = WorkspaceState::load(&root);
        assert_eq!(loaded.expanded_dirs, vec!["src"]);
        assert_eq!(
            loaded.file_encodings.get("docs/gbk-sample.txt"),
            Some(&"GBK".to_string())
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
