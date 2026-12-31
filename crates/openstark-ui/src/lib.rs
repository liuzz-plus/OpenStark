//! OpenStark 界面层：自定义窗口外壳。
//!
//! 窗口骨架与 `docs/交互设计.md` 一致：沉浸式无标题栏，标签栏即顶栏；
//! 左侧 60px 应用工具栏 + 248px 侧栏 + 主区（标签栏 / 面包屑 / 编辑区 / 状态栏）。

pub mod actions;
pub mod assets;
pub mod clipboard_files;
pub mod db;
/// 数据库凭据存储入口（见 [`db::credentials`]）。
pub mod db_credentials {
    pub use crate::db::credentials::*;
}
pub mod editor;
pub mod git_diff;
pub mod knowledge;
pub mod lsp_bridge;
pub mod outline;
pub mod preview;
pub mod preview_image;
pub mod remote;
pub mod session;
pub mod settings;
pub mod shell;
pub mod syntax;
pub mod tasks;
pub mod terminal;
pub mod text_io;
pub mod theme;
pub mod tokio_rt;
pub mod upgrade;
pub mod workspace;
pub mod workspace_config;

pub use shell::AppShell;
