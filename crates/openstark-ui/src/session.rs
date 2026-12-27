//! 会话状态与最近工作区：`<data>/state/session.toml`。
//!
//! 记录上次工作区、打开的本地文件与最近工作区列表，启动时用于会话恢复。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 最多保留的最近工作区数量。
pub const MAX_RECENT: usize = 10;

/// 会话与最近工作区状态。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionState {
    /// 上次打开的工作区根目录。
    pub last_workspace: Option<String>,
    /// 上次打开的本地文件（按标签顺序）。
    pub open_files: Vec<String>,
    /// 上次激活的文件。
    pub active_file: Option<String>,
    /// 最近打开的项目（最新在前）。
    pub recent_projects: Vec<String>,
    /// 按文件的字符集记忆（绝对路径 → 字符集），重开同一文件时沿用。
    /// 与打开过的工作区/文件一样属于本机状态，不进 `settings.toml`。
    pub file_encodings: std::collections::HashMap<String, String>,
}

impl SessionState {
    /// 会话文件路径：`<data>/state/session.toml`。
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("state").join("session.toml")
    }

    /// 从数据目录加载；不存在或损坏时返回默认值。
    pub fn load(data_dir: &Path) -> Self {
        std::fs::read_to_string(Self::path(data_dir))
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// 保存到数据目录。
    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        let path = Self::path(data_dir);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, toml::to_string_pretty(self)?)?;
        Ok(())
    }

    /// 记录打开过的项目（去重并置顶，保留最近 [`MAX_RECENT`] 条）。
    pub fn touch_recent(&mut self, root: &Path) {
        let text = root.to_string_lossy().into_owned();
        self.recent_projects.retain(|item| item != &text);
        self.recent_projects.insert(0, text);
        self.recent_projects.truncate(MAX_RECENT);
    }

    /// 记录当前会话的工作区与打开的文件。
    pub fn update_from_tabs(
        &mut self,
        workspace: Option<&Path>,
        files: &[String],
        active: Option<&str>,
    ) {
        self.last_workspace = workspace.map(|path| path.to_string_lossy().into_owned());
        self.open_files = files.to_vec();
        self.active_file = active.map(ToOwned::to_owned);
    }
}

#[cfg(test)]
mod tests {
    use super::SessionState;
    use std::path::Path;

    #[test]
    fn recent_projects_dedupe_and_cap() {
        let mut state = SessionState::default();
        for i in 0..15 {
            state.touch_recent(Path::new(&format!("C:/proj/{i}")));
        }
        assert_eq!(state.recent_projects.len(), super::MAX_RECENT);
        assert_eq!(state.recent_projects[0], "C:/proj/14");
        state.touch_recent(Path::new("C:/proj/10"));
        assert_eq!(state.recent_projects[0], "C:/proj/10");
        assert_eq!(state.recent_projects.len(), super::MAX_RECENT);
    }

    #[test]
    fn round_trips_session_state() {
        let dir = std::env::temp_dir().join(format!("openstark-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut state = SessionState::default();
        state.touch_recent(Path::new("C:/work/a"));
        state.update_from_tabs(
            Some(Path::new("C:/work/a")),
            &["C:/work/a/Main.java".into()],
            Some("C:/work/a/Main.java"),
        );
        state.save(&dir).unwrap();
        let loaded = SessionState::load(&dir);
        assert_eq!(loaded.last_workspace.as_deref(), Some("C:/work/a"));
        assert_eq!(loaded.open_files.len(), 1);
        assert_eq!(loaded.recent_projects, vec!["C:/work/a"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
