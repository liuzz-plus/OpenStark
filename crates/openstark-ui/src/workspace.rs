//! 工作区：文件夹打开、文件树、文件操作、模糊匹配与文件监听。
//!
//! 工作区配置与状态保存在应用数据目录 `data/workspaces/<工作区标识>/`，不写入工作区文件夹。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

/// 文件树中的一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    /// 绝对路径。
    pub path: PathBuf,
    /// 相对工作区根的路径（正斜杠）。
    pub relative: String,
    /// 显示名。
    pub name: String,
    /// 缩进层级。
    pub depth: usize,
    /// 是否为目录。
    pub is_dir: bool,
    /// 目录是否展开。
    pub expanded: bool,
}

/// 快速打开候选项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickOpenItem {
    /// 绝对路径。
    pub path: PathBuf,
    /// 相对路径（正斜杠）。
    pub relative: String,
    /// 匹配得分。
    pub score: i32,
}

/// 打开的工作区。
pub struct Workspace {
    root: Option<PathBuf>,
    expanded: HashSet<PathBuf>,
    /// 所有普通文件（相对路径），用于快速打开。
    all_files: Vec<PathBuf>,
    /// 监听器与事件通道（保持 watcher 存活）。
    watcher: Option<RecommendedWatcher>,
    events: Option<async_channel::Receiver<()>>,
    /// 最近一次刷新后文件列表是否变化，用于决定是否重载展开状态。
    version: u64,
    /// 是否已排队一次防抖刷新。
    refresh_scheduled: bool,
    /// 应用数据目录（工作区配置与状态保存在 `<data>/workspaces/<工作区标识>/`）。
    data_dir: Option<PathBuf>,
    /// 工作区项目配置（`<data>/workspaces/<工作区标识>/workspace.toml`）。
    config: crate::workspace_config::WorkspaceConfig,
    /// 工作区本机状态（`<data>/workspaces/<工作区标识>/state.toml`）：展开目录与字符集记忆。
    state: crate::workspace_config::WorkspaceState,
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

impl Workspace {
    /// 未打开任何文件夹的空工作区。
    pub fn new() -> Self {
        Self {
            root: None,
            data_dir: None,
            expanded: HashSet::new(),
            all_files: Vec::new(),
            watcher: None,
            events: None,
            version: 0,
            refresh_scheduled: false,
            config: Default::default(),
            state: Default::default(),
        }
    }

    /// 打开文件夹并按默认展开根目录（不指定应用数据目录，仅用于测试/无持久化场景）。
    pub fn open(root: impl Into<PathBuf>) -> Self {
        Self::open_in(None, root)
    }

    /// 打开文件夹并读取应用数据目录中的工作区配置与状态。
    ///
    /// 旧版 `<工作区>/.openstark/` 会自动迁移到应用数据目录并清理，避免污染工作区文件夹。
    pub fn open_in(data_dir: Option<&Path>, root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let mut workspace = Self::new();
        workspace.root = Some(root.clone());
        workspace.data_dir = data_dir.map(Path::to_path_buf);
        if let Some(data_dir) = data_dir {
            crate::workspace_config::migrate_legacy(data_dir, &root);
        }
        workspace.config = crate::workspace_config::WorkspaceConfig::load(data_dir, &root);
        workspace.state = crate::workspace_config::WorkspaceState::load(data_dir, &root);
        // 根目录始终展开；其余已展开目录从工作区状态恢复
        workspace.expanded.insert(root.clone());
        for rel in &workspace.state.expanded_dirs {
            let path = root.join(rel);
            if path.is_dir() {
                workspace.expanded.insert(path);
            }
        }
        workspace.start_watcher();
        workspace.refresh_file_index();
        workspace.version += 1;
        workspace
    }

    /// 工作区项目配置。
    pub fn config(&self) -> &crate::workspace_config::WorkspaceConfig {
        &self.config
    }

    /// 工作区状态（只读）。
    pub fn state(&self) -> &crate::workspace_config::WorkspaceState {
        &self.state
    }

    /// 工作区状态（可修改字符集记忆，修改后需调用 [`Self::save_encoding_state`]）。
    pub fn state_mut(&mut self) -> &mut crate::workspace_config::WorkspaceState {
        &mut self.state
    }

    /// 把字符集记忆写入应用数据目录的 `state.toml`（保留已展开目录）。
    pub fn save_encoding_state(&self) {
        self.save_state();
    }

    /// 把当前展开目录写入应用数据目录的 `state.toml`。
    pub fn save_state(&self) {
        let Some(root) = self.root.as_deref() else {
            return;
        };
        let mut state = self.state.clone();
        state.expanded_dirs = self
            .expanded
            .iter()
            .filter(|path| path.as_path() != root)
            .filter_map(|path| path.strip_prefix(root).ok())
            .map(|rel| rel.to_string_lossy().replace('\\', "/"))
            .collect();
        state.expanded_dirs.sort();
        let _ = state.save(self.data_dir.as_deref(), root);
    }

    /// 工作区根目录。
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// 工作区名称（根目录名）。
    pub fn name(&self) -> String {
        self.root
            .as_ref()
            .and_then(|root| root.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "未打开文件夹".into())
    }

    /// 版本号（内容变化时递增，供 UI 判断是否需要重绘）。
    pub fn version(&self) -> u64 {
        self.version
    }

    /// 文件监听事件通道；收到事件后调用 [`Self::refresh_file_index`]。
    pub fn events(&self) -> Option<async_channel::Receiver<()>> {
        self.events.clone()
    }

    /// 重新扫描文件索引（跳过 `target`、`.git`、`node_modules` 等目录）。
    pub fn refresh_file_index(&mut self) {
        let Some(root) = self.root.clone() else {
            self.all_files.clear();
            return;
        };
        let mut files = Vec::new();
        collect_files(&root, &root, &mut files, 0);
        files.sort();
        self.all_files = files;
        self.version += 1;
    }

    /// 生成当前展开状态下的文件树行。
    pub fn tree_rows(&self) -> Vec<TreeRow> {
        let Some(root) = self.root.clone() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        self.push_dir_rows(&root, &root, 0, &mut rows);
        rows
    }

    fn push_dir_rows(&self, root: &Path, dir: &Path, depth: usize, rows: &mut Vec<TreeRow>) {
        let mut entries: Vec<(PathBuf, bool)> = match std::fs::read_dir(dir) {
            Ok(read_dir) => read_dir
                .filter_map(|entry| entry.ok())
                .filter_map(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if is_ignored_name(&name) {
                        return None;
                    }
                    let path = entry.path();
                    let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                    Some((path, is_dir))
                })
                .collect(),
            Err(_) => return,
        };
        entries.sort_by(|a, b| {
            // 目录在前，再按名称不区分大小写排序
            b.1.cmp(&a.1).then_with(|| {
                a.0.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .cmp(
                        &b.0.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_ascii_lowercase(),
                    )
            })
        });
        for (path, is_dir) in entries {
            let base_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            // 空目录链：先算出整条链的最深目录，收起与展开以最深路径为键。
            let mut merged_path = path.clone();
            let mut chain: Vec<String> = vec![base_name.clone()];
            if is_dir {
                while let Some(child) = single_child_dir(&merged_path) {
                    let child_name = child
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    chain.push(child_name);
                    merged_path = child;
                }
            }
            // 原型 v2：合并链位于 Java 包路径（src/main/java、src/test/java 及其下）时用点号连接，
            // 其余目录用斜杠连接（如 src/main/java 合并链仍显示 java.com.acme.order，src 链显示 src/main）。
            let top_rel = relative_path(root, &path);
            let deep_rel = relative_path(root, &merged_path);
            let is_pkg = |rel: &str| {
                rel == "src/main/java"
                    || rel == "src/test/java"
                    || rel.starts_with("src/main/java/")
                    || rel.starts_with("src/test/java/")
            };
            let join = if is_pkg(&top_rel) || is_pkg(&deep_rel) {
                "."
            } else {
                "/"
            };
            let merged_name = chain.join(join);
            let expanded = is_dir && self.expanded.contains(&merged_path);
            rows.push(TreeRow {
                relative: relative_path(root, &merged_path),
                path: merged_path.clone(),
                // 收起时只显示首层目录名，展开一次即显示整条链的合并名。
                name: if expanded { merged_name } else { base_name },
                depth,
                is_dir,
                expanded,
            });
            if is_dir && expanded {
                self.push_dir_rows(root, &merged_path, depth + 1, rows);
            }
        }
    }

    /// 切换目录展开状态。
    pub fn toggle_dir(&mut self, path: &Path) {
        if self.expanded.contains(path) {
            self.expanded.remove(path);
        } else {
            self.expanded.insert(path.to_path_buf());
        }
        self.version += 1;
        self.save_state();
    }

    /// 展开目录（用于定位文件）。
    pub fn expand_dir(&mut self, path: &Path) {
        if self.expanded.insert(path.to_path_buf()) {
            self.version += 1;
            self.save_state();
        }
    }

    /// 收起指定目录（保留其父级展开状态）。
    pub fn collapse_dir(&mut self, path: &Path) {
        if self.expanded.remove(path) {
            self.version += 1;
            self.save_state();
        }
    }

    /// 收起全部目录，仅保留根。
    pub fn collapse_all(&mut self) {
        let root = self.root.clone();
        self.expanded.clear();
        if let Some(root) = root {
            self.expanded.insert(root);
        }
        self.version += 1;
        self.save_state();
    }

    /// 快速打开候选：按模糊匹配得分排序。
    pub fn fuzzy_files(&self, query: &str) -> Vec<QuickOpenItem> {
        let mut items: Vec<QuickOpenItem> = self
            .all_files
            .iter()
            .filter_map(|path| {
                let relative = relative_path(self.root.as_deref()?, path);
                let score = fuzzy_score(&relative, query)?;
                Some(QuickOpenItem {
                    path: path.clone(),
                    relative,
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
        items
    }

    /// 创建空文件并返回路径。
    pub fn create_file(&self, relative: &str) -> anyhow::Result<PathBuf> {
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("未打开文件夹"))?;
        let path = root.join(relative.trim());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if path.exists() {
            anyhow::bail!("文件已存在: {relative}");
        }
        std::fs::write(&path, "")?;
        Ok(path)
    }

    /// 创建文件夹并返回路径。
    pub fn create_dir(&self, relative: &str) -> anyhow::Result<PathBuf> {
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("未打开文件夹"))?;
        let path = root.join(relative.trim());
        std::fs::create_dir_all(&path)?;
        Ok(path)
    }

    /// 重命名文件或文件夹，返回新路径。
    pub fn rename(&self, path: &Path, new_relative: &str) -> anyhow::Result<PathBuf> {
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("未打开文件夹"))?;
        let target = root.join(new_relative.trim());
        if target.exists() {
            anyhow::bail!("目标已存在: {new_relative}");
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(path, &target)?;
        Ok(target)
    }

    /// 删除文件或文件夹（目录递归删除）。
    pub fn delete(&self, path: &Path) -> anyhow::Result<()> {
        if path.is_dir() {
            std::fs::remove_dir_all(path)?;
        } else if path.exists() {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    fn start_watcher(&mut self) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let (tx, rx) = async_channel::unbounded();
        let watcher = notify::recommended_watcher(move |event: Result<Event, notify::Error>| {
            if let Ok(event) = event
                && !event.paths.is_empty()
            {
                let _ = tx.try_send(());
            }
        });
        if let Ok(mut watcher) = watcher
            && watcher.watch(&root, RecursiveMode::Recursive).is_ok()
        {
            self.watcher = Some(watcher);
            self.events = Some(rx);
        }
    }

    /// 触发一次延迟后的刷新（避免 watcher 高频事件导致抖动）。
    pub fn schedule_refresh(&mut self, cx: &mut gpui::Context<Self>) {
        if self.events.is_none() {
            return;
        }
        if self.refresh_scheduled {
            return;
        }
        self.refresh_scheduled = true;
        let Some(events) = self.events.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(1))
                    .await;
                let mut got = false;
                while events.try_recv().is_ok() {
                    got = true;
                }
                if !got {
                    // 等待下次事件：轮询间隔 250ms
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    while events.try_recv().is_ok() {
                        got = true;
                    }
                }
                if got {
                    let _ = this.update(cx, |workspace, cx| {
                        workspace.refresh_scheduled = false;
                        workspace.refresh_file_index();
                        cx.notify();
                    });
                    break;
                }
            }
        })
        .detach();
    }
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 24 {
        return;
    }
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.filter_map(|entry| entry.ok()) {
        let name = entry.file_name();
        let name_text = name.to_string_lossy();
        if is_ignored_name(&name_text) {
            continue;
        }
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => collect_files(root, &path, out, depth + 1),
            Ok(kind) if kind.is_file() => out.push(path),
            _ => {}
        }
    }
    let _ = root;
}

/// 目录只有一个非忽略子项且该子项也是目录时返回它，用于合并空目录链。
fn single_child_dir(dir: &Path) -> Option<PathBuf> {
    let read_dir = std::fs::read_dir(dir).ok()?;
    let mut found: Option<PathBuf> = None;
    for entry in read_dir.filter_map(|entry| entry.ok()) {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if is_ignored_name(&name) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            return None;
        }
        found = Some(entry.path());
    }
    found
}

fn is_ignored_name(name: &str) -> bool {
    matches!(
        name,
        "target"
            | ".git"
            | "node_modules"
            | "dist"
            | "build"
            | ".idea"
            | ".vscode"
            | ".openstark"
            | "__pycache__"
    )
}

/// 相对路径（正斜杠）。
pub fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// 模糊匹配：返回得分，`None` 表示不匹配。
///
/// 使用 `nucleo-matcher` 的子序列匹配（不区分大小写、词首与连续命中加权），
/// 得分统一为 `i32`，越高越靠前。
pub fn fuzzy_score(candidate: &str, query: &str) -> Option<i32> {
    use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
    use nucleo_matcher::{Config, Matcher};
    if query.is_empty() {
        return Some(0);
    }
    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
    let mut buf = Vec::new();
    let haystack = nucleo_matcher::Utf32Str::new(candidate, &mut buf);
    pattern
        .score(haystack, &mut matcher)
        .map(|score| score as i32)
}

#[cfg(test)]
mod tests {
    use super::{Workspace, fuzzy_score, relative_path};
    use std::path::Path;

    fn temp_project(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("openstark-workspace-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src/main/java")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(
            dir.join("src/main/java/OrderService.java"),
            "class OrderService {}",
        )
        .unwrap();
        std::fs::write(dir.join("pom.xml"), "<project/>").unwrap();
        std::fs::write(dir.join("README.md"), "# readme").unwrap();
        std::fs::write(dir.join("target/ignored.class"), "x").unwrap();
        dir
    }

    #[test]
    fn opens_folder_and_lists_tree_rows() {
        let dir = temp_project("tree");
        let mut workspace = Workspace::open(&dir);
        assert_eq!(workspace.name(), dir.file_name().unwrap().to_string_lossy());
        let rows = workspace.tree_rows();
        assert!(
            rows.iter()
                .any(|row| row.name.starts_with("src") && row.is_dir)
        );
        assert!(rows.iter().any(|row| row.name == "pom.xml"));
        assert!(!rows.iter().any(|row| row.name == "target"));

        // 收起时只显示 src；展开一次即展开整条链 src/main/java，并列出其子项
        let src = rows
            .iter()
            .find(|row| row.name == "src")
            .expect("collapsed src")
            .clone();
        assert_eq!(src.depth, 0);
        workspace.toggle_dir(&src.path);
        let rows = workspace.tree_rows();
        // 原型 v2：合并链的链首或链尾位于 Java 包路径（src/main/java、src/test/java 及其下）时
        // 用点号连接，其余目录用斜杠连接；src→main→java 合并后显示 src.main.java。
        let merged = rows
            .iter()
            .find(|row| row.name == "src.main.java")
            .expect("merged src.main.java")
            .clone();
        assert_eq!(merged.depth, 0);
        assert!(merged.expanded);
        let file = rows
            .iter()
            .find(|row| row.name == "OrderService.java")
            .unwrap();
        assert_eq!(file.depth, 1);

        // 再点一次收起：恢复首层名 src，子项隐藏
        workspace.toggle_dir(&merged.path);
        let rows = workspace.tree_rows();
        assert!(rows.iter().any(|row| row.name == "src"));
        assert!(
            !rows
                .iter()
                .any(|row| row.name.contains("OrderService.java"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fuzzy_matching_ranks_filename_hits() {
        assert!(fuzzy_score("src/main/java/OrderService.java", "orderservice").unwrap() > 0);
        assert!(fuzzy_score("src/main/java/OrderService.java", "osv").is_some());
        assert!(fuzzy_score("README.md", "xyz").is_none());

        let dir = temp_project("fuzzy");
        let workspace = Workspace::open(&dir);
        let items = workspace.fuzzy_files("order");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].relative, "src/main/java/OrderService.java");
        // target 目录被忽略
        assert!(workspace.fuzzy_files("ignored").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_rename_delete_round_trip() {
        let dir = temp_project("ops");
        let workspace = Workspace::open(&dir);
        let file = workspace.create_file("docs/note.md").unwrap();
        assert!(file.is_file());
        let renamed = workspace.rename(&file, "docs/renamed.md").unwrap();
        assert!(renamed.is_file());
        assert!(!file.exists());
        workspace.delete(&renamed).unwrap();
        assert!(!renamed.exists());
        let folder = workspace.create_dir("empty").unwrap();
        assert!(folder.is_dir());
        workspace.delete(&folder).unwrap();
        assert!(!folder.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compacts_single_child_directory_chains() {
        let dir = temp_project("compact");
        std::fs::create_dir_all(dir.join("a/b/c")).unwrap();
        std::fs::write(dir.join("a/b/c/Note.md"), "# note").unwrap();
        let mut workspace = Workspace::open(&dir);
        // 收起时只显示首层目录名
        let rows = workspace.tree_rows();
        let row = rows
            .iter()
            .find(|row| row.name == "a")
            .expect("collapsed row")
            .clone();
        assert!(row.is_dir);
        // 收起时名称只有首层，但路径键仍是合并链的最深目录，展开状态与它绑定
        assert_eq!(row.relative, "a/b/c");
        assert!(
            !rows
                .iter()
                .any(|row| row.name == "a/b" || row.name == "a/b/c")
        );

        // 展开一次即展开整条链 a/b/c，并列出其子项
        workspace.toggle_dir(&row.path);
        let rows = workspace.tree_rows();
        let merged = rows
            .iter()
            .find(|row| row.name == "a/b/c")
            .expect("merged row after expand")
            .clone();
        assert!(merged.is_dir);
        assert_eq!(merged.relative, "a/b/c");
        assert!(merged.expanded);
        assert!(rows.iter().any(|row| row.name == "Note.md"));

        // 收起后恢复首层名 a，且不再显示 a/b 或 a/b/c
        workspace.toggle_dir(&merged.path);
        let rows = workspace.tree_rows();
        assert!(rows.iter().any(|row| row.name == "a"));
        assert!(
            !rows
                .iter()
                .any(|row| row.name == "a/b" || row.name == "a/b/c")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn relative_path_uses_forward_slashes() {
        assert_eq!(
            relative_path(Path::new(r"C:\proj"), Path::new(r"C:\proj\src\main.java")),
            "src/main.java"
        );
    }
}
