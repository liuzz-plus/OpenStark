//! 工作区级配置与状态：保存在应用数据目录 `<data>/workspaces/<工作区标识>/`。
//!
//! - `workspace.toml`：工作区项目配置；字段非空时覆盖全局设置。
//! - `state.toml`：本机工作区状态（展开目录、每文件字符集记忆）。
//!
//! 工作区不再在项目文件夹内创建 `.openstark/`；旧的 `<工作区>/.openstark/` 在打开工作区时
//! 自动迁移到应用数据目录，并在只剩本应用文件时清理原目录。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::settings::LspSettings;

/// 应用数据目录下工作区数据的父目录。
pub const WORKSPACES_DIR: &str = "workspaces";

/// 工作区配置文件（存放在工作区数据目录）。
pub const WORKSPACE_CONFIG_FILE: &str = "workspace.toml";

/// 工作区状态文件（存放在工作区数据目录）。
pub const WORKSPACE_STATE_FILE: &str = "state.toml";

/// 旧版工作区私有目录（仅用于迁移）。
pub const LEGACY_WORKSPACE_DIR: &str = ".openstark";

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// 工作区标识：`<目录名>-<路径哈希>`。
///
/// Windows 路径大小写不敏感，所以哈希前会把路径统一转成小写再计算；
/// 同一目录始终得到同一标识，不同路径则区分开。
pub fn workspace_key(root: &Path) -> String {
    let resolved = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let normalized = resolved.to_string_lossy().replace('\\', "/").to_lowercase();
    let hash = fnv1a64(normalized.as_bytes());
    let name = resolved
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let name = name.trim_matches('.').trim_matches('_');
    if name.is_empty() {
        format!("{hash:016x}")
    } else {
        format!("{name}-{hash:016x}")
    }
}

/// 工作区在应用数据目录下的目录：`<data>/workspaces/<工作区标识>/`。
pub fn workspace_dir(data_dir: &Path, root: &Path) -> PathBuf {
    data_dir.join(WORKSPACES_DIR).join(workspace_key(root))
}

/// 工作区配置文件路径：`<data>/workspaces/<工作区标识>/workspace.toml`。
pub fn config_path(data_dir: &Path, root: &Path) -> PathBuf {
    workspace_dir(data_dir, root).join(WORKSPACE_CONFIG_FILE)
}

/// 工作区状态文件路径：`<data>/workspaces/<工作区标识>/state.toml`。
pub fn state_path(data_dir: &Path, root: &Path) -> PathBuf {
    workspace_dir(data_dir, root).join(WORKSPACE_STATE_FILE)
}

/// 旧版工作区私有目录路径：`<工作区>/.openstark/`。
pub fn legacy_dir(root: &Path) -> PathBuf {
    root.join(LEGACY_WORKSPACE_DIR)
}

fn read_toml<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str(&text).ok())
}

/// 把旧版 `<工作区>/.openstark/` 中的配置与状态迁移到应用数据目录。
///
/// 应用数据目录中已有同名文件时不覆盖；只删除迁移走的两个文件，原目录仅在清空后删除，
/// 避免误删用户放入的其它文件。返回是否发生迁移。
pub fn migrate_legacy(data_dir: &Path, root: &Path) -> bool {
    let legacy = legacy_dir(root);
    if !legacy.is_dir() {
        return false;
    }
    let target = workspace_dir(data_dir, root);
    let mut migrated = false;
    for name in [WORKSPACE_CONFIG_FILE, WORKSPACE_STATE_FILE] {
        let source = legacy.join(name);
        if !source.is_file() {
            continue;
        }
        let destination = target.join(name);
        if !destination.is_file() {
            let copied = std::fs::create_dir_all(&target)
                .and_then(|_| std::fs::copy(&source, &destination))
                .is_ok();
            if !copied {
                continue;
            }
            migrated = true;
        }
        // 迁移成功，或应用数据目录已有新文件：清理旧副本
        let _ = std::fs::remove_file(&source);
    }
    // 仅在只剩空目录时移除（有其它用户文件则保留）
    let _ = std::fs::remove_dir(&legacy);
    migrated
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
    /// 读取工作区配置；应用数据目录中不存在时回退旧版 `.openstark/workspace.toml`，
    /// 文件不存在或解析失败时返回空配置（不阻断打开）。
    pub fn load(data_dir: Option<&Path>, root: &Path) -> Self {
        if let Some(data_dir) = data_dir
            && let Some(config) = read_toml(&config_path(data_dir, root))
        {
            return config;
        }
        read_toml(&legacy_dir(root).join(WORKSPACE_CONFIG_FILE)).unwrap_or_default()
    }

    /// 从 TOML 文本解析。
    pub fn from_toml(text: &str) -> anyhow::Result<Self> {
        Ok(toml::from_str(text)?)
    }

    /// 是否存在工作区配置文件（应用数据目录或旧版位置）。
    pub fn exists(data_dir: Option<&Path>, root: &Path) -> bool {
        data_dir.is_some_and(|data_dir| config_path(data_dir, root).is_file())
            || legacy_dir(root).join(WORKSPACE_CONFIG_FILE).is_file()
    }

    /// 保存到应用数据目录的 `workspaces/<工作区标识>/workspace.toml`。
    pub fn save(&self, data_dir: &Path, root: &Path) -> anyhow::Result<()> {
        let path = config_path(data_dir, root);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, toml::to_string_pretty(self)?)?;
        Ok(())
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
    /// 读取工作区状态；应用数据目录中不存在时回退旧版 `.openstark/state.toml`，
    /// 不存在或损坏时返回空状态。
    pub fn load(data_dir: Option<&Path>, root: &Path) -> Self {
        if let Some(data_dir) = data_dir
            && let Some(state) = read_toml(&state_path(data_dir, root))
        {
            return state;
        }
        read_toml(&legacy_dir(root).join(WORKSPACE_STATE_FILE)).unwrap_or_default()
    }

    /// 保存到应用数据目录的 `workspaces/<工作区标识>/state.toml`。
    pub fn save(&self, data_dir: Option<&Path>, root: &Path) -> anyhow::Result<()> {
        let Some(data_dir) = data_dir else {
            return Ok(());
        };
        let path = state_path(data_dir, root);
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

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("openstark-ws-config-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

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
    fn workspace_key_is_stable_and_under_app_data_dir() {
        let base = temp_dir("key");
        let root = base.join("project");
        std::fs::create_dir_all(&root).unwrap();
        let stats = temp_dir("key-data");

        let key = workspace_key(&root);
        assert!(key.starts_with("project-"));
        assert_eq!(key, workspace_key(&root));
        assert!(workspace_dir(&stats, &root).starts_with(&stats));
        assert!(config_path(&stats, &root).ends_with("workspace.toml"));
        assert!(state_path(&stats, &root).ends_with("state.toml"));

        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&stats);
    }

    #[test]
    fn state_roundtrip_keeps_relative_keys() {
        let data_dir = temp_dir("state-data");
        let root = temp_dir("state-root");
        let mut state = WorkspaceState::default();
        state.expanded_dirs.push("src".into());
        state
            .file_encodings
            .insert("docs/gbk-sample.txt".into(), "GBK".into());
        state.save(Some(&data_dir), &root).unwrap();
        let loaded = WorkspaceState::load(Some(&data_dir), &root);
        assert_eq!(loaded.expanded_dirs, vec!["src"]);
        assert_eq!(
            loaded.file_encodings.get("docs/gbk-sample.txt"),
            Some(&"GBK".to_string())
        );
        // 应用数据目录保存，不在工作区目录内创建任何文件
        assert!(!root.join(LEGACY_WORKSPACE_DIR).exists());
        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_openstark_migrates_into_app_data_dir_and_is_cleaned() {
        let data_dir = temp_dir("migrate-data");
        let root = temp_dir("migrate-root");
        let legacy = legacy_dir(&root);
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join(WORKSPACE_CONFIG_FILE), "tabSize = 2\n").unwrap();
        std::fs::write(
            legacy.join(WORKSPACE_STATE_FILE),
            "expandedDirs = [\"src\"]\n\n[fileEncodings]\n\"a.txt\" = \"GBK\"\n",
        )
        .unwrap();

        assert!(migrate_legacy(&data_dir, &root));
        let config = WorkspaceConfig::load(Some(&data_dir), &root);
        assert_eq!(config.tab_size, 2);
        let state = WorkspaceState::load(Some(&data_dir), &root);
        assert_eq!(state.expanded_dirs, vec!["src"]);
        assert_eq!(state.file_encodings.get("a.txt"), Some(&"GBK".to_string()));
        assert!(!legacy.exists());
        assert!(config_path(&data_dir, &root).is_file());
        assert!(state_path(&data_dir, &root).is_file());

        // 旧目录有其它文件时只迁移本应用文件，保留用户文件
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join(WORKSPACE_STATE_FILE), "expandedDirs = []\n").unwrap();
        std::fs::write(legacy.join("notes.txt"), "keep").unwrap();
        migrate_legacy(&data_dir, &root);
        assert!(!legacy.join(WORKSPACE_STATE_FILE).exists());
        assert!(legacy.join("notes.txt").is_file());
        assert!(legacy.exists());

        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&root);
    }
}
