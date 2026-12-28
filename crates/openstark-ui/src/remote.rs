//! 远端工作区界面状态：连接表单、连接分组与文件树、状态栏标识与结果转换。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use openstark_remote::client::RemoteWorkspace;
use openstark_remote::config::{RemoteConfig, RemoteConnection, RemoteKind};
use openstark_remote::protocol::{
    RemoteBranch, RemoteChange, RemoteCommit, RemoteDiffLine, RemoteEntry, RemoteFileDiff,
    RemoteHit, RemoteSnapshot, RemoteStash,
};

/// 连接对话框表单状态。
#[derive(Debug, Clone)]
pub struct ConnectForm {
    /// 显示名称。
    pub name: String,
    /// 连接类型。
    pub kind: RemoteKind,
    /// 分组（SSH 默认「SSH」，WSL 默认「本地 WSL」）。
    pub group: String,
    /// SSH 主机或 WSL 发行版。
    pub host: String,
    /// SSH 端口（空或 0 表示默认 22）。
    pub port: String,
    /// 远端工作区路径。
    pub path: String,
    /// SSH 私钥文件路径（空表示使用默认密钥/agent）。
    pub identity: String,
}

impl Default for ConnectForm {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: RemoteKind::Ssh,
            group: "SSH".into(),
            host: String::new(),
            port: String::new(),
            path: String::new(),
            identity: String::new(),
        }
    }
}

impl ConnectForm {
    /// 从已保存连接构造编辑表单。
    pub fn from_connection(connection: &RemoteConnection) -> Self {
        Self {
            name: connection.name.clone(),
            kind: connection.kind,
            group: connection.group.clone(),
            host: connection.host.clone(),
            port: if connection.port == 0 {
                String::new()
            } else {
                connection.port.to_string()
            },
            path: connection.path.clone(),
            identity: connection.identity.clone(),
        }
    }

    /// 切换连接类型并同步默认分组。
    pub fn set_kind(&mut self, kind: RemoteKind) {
        self.kind = kind;
        if self.group.trim().is_empty()
            || self.group == "SSH" && kind == RemoteKind::Wsl
            || self.group == "本地 WSL" && kind == RemoteKind::Ssh
        {
            self.group = default_group(kind).into();
        }
    }

    /// 校验并转换为连接配置。
    pub fn to_connection(&self) -> Result<RemoteConnection, String> {
        let host = self.host.trim();
        if host.is_empty() {
            return Err(match self.kind {
                RemoteKind::Ssh => "请输入 SSH 主机".into(),
                RemoteKind::Wsl => "请输入 WSL 发行版".into(),
            });
        }
        let path = self.path.trim().replace('\\', "/");
        if path.is_empty() {
            return Err("请输入远端工作区目录".into());
        }
        let port_text = self.port.trim();
        let port = if port_text.is_empty() {
            0
        } else {
            port_text
                .parse::<u16>()
                .map_err(|_| "端口必须是 1–65535 的数字".to_owned())?
        };
        let name = if self.name.trim().is_empty() {
            host.to_owned()
        } else {
            self.name.trim().to_owned()
        };
        let group = if self.group.trim().is_empty() {
            default_group(self.kind).to_owned()
        } else {
            self.group.trim().to_owned()
        };
        Ok(RemoteConnection {
            name,
            kind: self.kind,
            group,
            host: host.to_owned(),
            path,
            port,
            identity: self.identity.trim().to_owned(),
        })
    }
}

fn default_group(kind: RemoteKind) -> &'static str {
    match kind {
        RemoteKind::Ssh => "SSH",
        RemoteKind::Wsl => "本地 WSL",
    }
}

/// 已建立的远端工作区会话。
#[derive(Clone)]
pub struct RemoteSession {
    /// 连接配置。
    pub connection: RemoteConnection,
    /// 远端工作区客户端。
    pub workspace: RemoteWorkspace,
}

/// 状态栏远端标识。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteStatus {
    /// 本地工作区。
    Local,
    /// 正在连接（显示目标名称）。
    Connecting(String),
    /// 已连接（显示 `SSH host · 工作区` 这类标识）。
    Connected(String),
}

/// 远端文件树行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteTreeRow {
    /// 相对路径（正斜杠）。
    pub relative: String,
    /// 名称。
    pub name: String,
    /// 缩进层级。
    pub depth: usize,
    /// 是否目录。
    pub is_dir: bool,
    /// 是否展开。
    pub expanded: bool,
}

/// 远端面板与工作区状态。
pub struct RemotePanelState {
    /// 已保存连接配置。
    pub config: RemoteConfig,
    /// 折叠的分组名。
    pub collapsed: HashSet<String>,
    /// 正在连接的目标名称。
    pub connecting: Option<String>,
    /// 最近一次连接错误。
    pub error: Option<String>,
    /// 连接对话框表单（`Some` 时显示对话框）。
    pub form: Option<ConnectForm>,
    /// 当前会话。
    pub session: Option<RemoteSession>,
    /// 远程目录列表缓存（相对路径 -> 条目，空串为根）。
    pub listings: HashMap<String, Vec<RemoteEntry>>,
    /// 展开的目录。
    pub expanded: HashSet<String>,
    /// 远端全部文件（快速打开用）。
    pub files: Vec<String>,
    /// 下一个远端 PTY 会话 id（客户端预分配）。
    pub next_pty_id: u64,
    /// 远端 Git 变更状态。
    pub changes: Vec<RemoteChange>,
    /// 远端当前分支。
    pub branch: String,
    /// 远端分支列表。
    pub branches: Vec<RemoteBranch>,
    /// 远端提交日志。
    pub log: Vec<RemoteCommit>,
    /// 远端 Stash。
    pub stashes: Vec<RemoteStash>,
    /// 远端 Git 是否已加载。
    pub git_loaded: bool,
    /// 远端分支浮层是否展开。
    pub branch_popover: bool,
    /// 远端 Git 选中文件。
    pub selected_file: Option<String>,
    /// 远端 Diff。
    pub diff: Option<RemoteFileDiff>,
    /// 远端 Git 反馈。
    pub feedback: Option<String>,
}

impl Default for RemotePanelState {
    fn default() -> Self {
        Self {
            config: RemoteConfig::default(),
            collapsed: HashSet::new(),
            connecting: None,
            error: None,
            form: None,
            session: None,
            listings: HashMap::new(),
            expanded: HashSet::new(),
            files: Vec::new(),
            next_pty_id: 1,
            changes: Vec::new(),
            branch: String::new(),
            branches: Vec::new(),
            log: Vec::new(),
            stashes: Vec::new(),
            git_loaded: false,
            branch_popover: false,
            selected_file: None,
            diff: None,
            feedback: None,
        }
    }
}

impl RemotePanelState {
    /// 从数据目录加载连接配置。
    pub fn load(data_dir: Option<&Path>) -> Self {
        let mut state = Self::default();
        if let Some(dir) = data_dir {
            state.config = RemoteConfig::load(dir);
        }
        state
    }

    /// 保存连接配置到数据目录。
    pub fn save(&self, data_dir: Option<&Path>) {
        if let Some(dir) = data_dir {
            let _ = self.config.save(dir);
        }
    }

    /// 状态栏当前标识。
    pub fn status(&self) -> RemoteStatus {
        if let Some(name) = &self.connecting {
            return RemoteStatus::Connecting(name.clone());
        }
        if let Some(session) = &self.session {
            return RemoteStatus::Connected(session.connection.label_with_project());
        }
        RemoteStatus::Local
    }

    /// 生成远端文件树行（按展开状态递归）。
    pub fn tree_rows(&self) -> Vec<RemoteTreeRow> {
        let mut rows = Vec::new();
        self.push_rows("", 0, &mut rows);
        rows
    }

    fn push_rows(&self, dir: &str, depth: usize, rows: &mut Vec<RemoteTreeRow>) {
        let Some(entries) = self.listings.get(dir) else {
            return;
        };
        let mut entries: Vec<&RemoteEntry> = entries.iter().collect();
        entries.sort_by(|a, b| {
            b.is_dir.cmp(&a.is_dir).then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
        });
        for entry in entries {
            let expanded = self.expanded.contains(&entry.relative);
            rows.push(RemoteTreeRow {
                relative: entry.relative.clone(),
                name: entry.name.clone(),
                depth,
                is_dir: entry.is_dir,
                expanded,
            });
            if entry.is_dir && expanded {
                self.push_rows(&entry.relative, depth + 1, rows);
            }
        }
    }

    /// 清除会话相关数据（断开连接时）。
    pub fn clear_session(&mut self) {
        self.session = None;
        self.listings.clear();
        self.expanded.clear();
        self.files.clear();
        self.connecting = None;
        self.error = None;
        self.changes.clear();
        self.branch.clear();
        self.branches.clear();
        self.log.clear();
        self.stashes.clear();
        self.git_loaded = false;
        self.branch_popover = false;
        self.selected_file = None;
        self.diff = None;
        self.feedback = None;
    }

    /// 应用远端 Git 摘要。
    pub fn apply_git(&mut self, git: &RemoteGitState) {
        self.changes = git.snapshot.changes.clone();
        self.branch = git
            .snapshot
            .head_branch
            .clone()
            .unwrap_or_else(|| "HEAD".into());
        self.branches = git.branches.clone();
        self.log = git.log.clone();
        self.stashes = git.stashes.clone();
        self.git_loaded = true;
    }
}

/// 远端 Diff 行转换。
fn to_diff_line(line: &RemoteDiffLine) -> openstark_git::DiffLine {
    let kind = match line.kind.as_str() {
        "added" => openstark_git::DiffLineKind::Added,
        "removed" => openstark_git::DiffLineKind::Removed,
        "hunk" => openstark_git::DiffLineKind::Hunk,
        _ => openstark_git::DiffLineKind::Context,
    };
    openstark_git::DiffLine {
        kind,
        old_lineno: line.old_lineno,
        new_lineno: line.new_lineno,
        content: line.content.clone(),
    }
}

/// 远端文件 Diff 转为本地同构结构（复用 Git 提交窗口的 Diff 视图）。
pub fn to_file_diff(diff: &RemoteFileDiff) -> openstark_git::FileDiff {
    openstark_git::FileDiff {
        path: PathBuf::from(&diff.path),
        additions: diff.additions,
        deletions: diff.deletions,
        lines: diff.lines.iter().map(to_diff_line).collect(),
        old_text: diff.old_text.clone(),
        new_text: diff.new_text.clone(),
        head_id: diff.head_id.clone(),
    }
}

/// 远端变更摘要转为本地 `Change` 列表。
pub fn to_changes(changes: &[RemoteChange]) -> Vec<openstark_git::Change> {
    changes
        .iter()
        .map(|change| {
            openstark_git::Change::from_remote(
                PathBuf::from(&change.path),
                change.letter,
                change.staged,
                change.untracked,
            )
        })
        .collect()
}

/// 远程仓库摘要集合（连接后一次性拉取）。
pub struct RemoteGitState {
    /// 状态。
    pub snapshot: RemoteSnapshot,
    /// 分支。
    pub branches: Vec<RemoteBranch>,
    /// 日志。
    pub log: Vec<RemoteCommit>,
    /// Stash。
    pub stashes: Vec<RemoteStash>,
}

/// 远端分支转为本地 `BranchInfo`。
pub fn to_branches(branches: &[RemoteBranch]) -> Vec<openstark_git::BranchInfo> {
    branches
        .iter()
        .map(|branch| openstark_git::BranchInfo {
            name: branch.name.clone(),
            remote: branch.remote,
            is_head: branch.is_head,
            tag: branch.tag,
            upstream: branch.upstream.clone(),
        })
        .collect()
}

/// 远端提交摘要转为本地 `CommitInfo`。
pub fn to_commits(commits: &[RemoteCommit]) -> Vec<openstark_git::CommitInfo> {
    commits
        .iter()
        .map(|commit| openstark_git::CommitInfo {
            id: commit.id.clone(),
            full_id: commit.full_id.clone(),
            summary: commit.summary.clone(),
            author: commit.author.clone(),
            time: commit.time,
            parents: commit.parents.clone(),
        })
        .collect()
}

/// 远端 Stash 条目转为本地 `StashInfo`。
pub fn to_stashes(stashes: &[RemoteStash]) -> Vec<openstark_git::StashInfo> {
    stashes
        .iter()
        .map(|stash| openstark_git::StashInfo {
            index: stash.index,
            message: stash.message.clone(),
        })
        .collect()
}

/// 远程路径拼成用于 LSP 的绝对路径字符串。
pub fn remote_absolute(root: &str, relative: &str) -> String {
    let root = root.trim_end_matches('/');
    let relative = relative.trim_start_matches('/');
    if root.is_empty() {
        format!("/{relative}")
    } else {
        format!("{root}/{relative}")
    }
}

/// 远端搜索命中转为本地 `SearchHit`（`path` 存相对路径）。
pub fn to_search_hits(hits: Vec<RemoteHit>) -> Vec<openstark_search::SearchHit> {
    hits.into_iter()
        .map(|hit| openstark_search::SearchHit {
            path: PathBuf::from(hit.path),
            line_number: hit.line_number,
            line: hit.line,
            ranges: hit
                .ranges
                .into_iter()
                .map(|(start, end)| start..end)
                .collect(),
        })
        .collect()
}

/// 由远端工作区在后台线程一次性拉取文件列表与 Git 摘要（非 Git 仓库时 Git 为 `None`）。
pub fn fetch_initial_state(
    session: &RemoteSession,
) -> anyhow::Result<(Vec<RemoteEntry>, Vec<String>, Option<RemoteGitState>)> {
    let workspace = &session.workspace;
    let root_entries = workspace.list_dir("")?;
    let files = workspace.walk()?;
    let handle = &workspace.handle;
    let root = &session.connection.path;
    let git = (|| -> anyhow::Result<RemoteGitState> {
        let snapshot: RemoteSnapshot = serde_json::from_value(
            handle.call("git_snapshot", serde_json::json!({ "root": root }))?,
        )?;
        let branches: Vec<RemoteBranch> = serde_json::from_value(
            handle.call("git_branches", serde_json::json!({ "root": root }))?,
        )?;
        let log: Vec<RemoteCommit> = serde_json::from_value(
            handle.call("git_log", serde_json::json!({ "root": root, "limit": 50 }))?,
        )?;
        let stashes: Vec<RemoteStash> = serde_json::from_value(
            handle.call("git_stash_list", serde_json::json!({ "root": root }))?,
        )?;
        Ok(RemoteGitState {
            snapshot,
            branches,
            log,
            stashes,
        })
    })()
    .ok();
    Ok((root_entries, files, git))
}

/// 连接初始化结果：会话、根目录条目、文件索引与 Git 摘要。
pub type ConnectResult = (
    RemoteSession,
    Vec<RemoteEntry>,
    Vec<String>,
    Option<RemoteGitState>,
);

/// 在后台线程建立连接并读取初始文件树与 Git 摘要（阻塞，供后台任务调用）。
pub fn connect_and_load(connection: &RemoteConnection) -> anyhow::Result<ConnectResult> {
    let workspace = openstark_remote::connect(connection)?;
    let session = RemoteSession {
        connection: connection.clone(),
        workspace,
    };
    let (entries, files, git) = fetch_initial_state(&session)?;
    Ok((session, entries, files, git))
}

/// 读取某个远端目录的条目并返回。
pub fn list_remote_dir(
    workspace: &RemoteWorkspace,
    relative: &str,
) -> anyhow::Result<Vec<RemoteEntry>> {
    workspace.list_dir(relative)
}

#[cfg(test)]
mod tests {
    use super::{ConnectForm, RemotePanelState};
    use openstark_remote::config::RemoteKind;
    use openstark_remote::protocol::RemoteEntry;

    #[test]
    fn connect_form_validates_and_defaults() {
        let mut form = ConnectForm {
            host: " deploy@10.0.0.5 ".into(),
            path: "/srv/app/".into(),
            group: "生产环境".into(),
            ..Default::default()
        };
        let connection = form.to_connection().unwrap();
        assert_eq!(connection.name, "deploy@10.0.0.5");
        assert_eq!(connection.kind, RemoteKind::Ssh);
        assert_eq!(connection.port, 0);
        assert_eq!(connection.path, "/srv/app/");

        form.set_kind(RemoteKind::Wsl);
        assert_eq!(form.group, "生产环境");
        form.group = "SSH".into();
        form.set_kind(RemoteKind::Wsl);
        assert_eq!(form.group, "本地 WSL");

        let mut invalid = ConnectForm::default();
        assert!(invalid.to_connection().is_err());
        invalid.host = "h".into();
        invalid.path = "/p".into();
        invalid.port = "abc".into();
        assert!(invalid.to_connection().is_err());
    }

    #[test]
    fn tree_rows_follow_expanded_state() {
        let mut state = RemotePanelState::default();
        state.listings.insert(
            String::new(),
            vec![
                RemoteEntry {
                    name: "src".into(),
                    relative: "src".into(),
                    is_dir: true,
                },
                RemoteEntry {
                    name: "README.md".into(),
                    relative: "README.md".into(),
                    is_dir: false,
                },
            ],
        );
        state.listings.insert(
            "src".into(),
            vec![RemoteEntry {
                name: "A.java".into(),
                relative: "src/A.java".into(),
                is_dir: false,
            }],
        );
        let rows = state.tree_rows();
        assert_eq!(rows.len(), 2);
        state.expanded.insert("src".into());
        let rows = state.tree_rows();
        assert_eq!(rows.len(), 3);
        let child = rows
            .iter()
            .find(|row| row.relative == "src/A.java")
            .expect("展开 src 后应包含子文件");
        assert_eq!(child.depth, 1);
        assert_eq!(rows[0].relative, "src");
    }
}
