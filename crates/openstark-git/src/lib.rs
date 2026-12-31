//! Git 能力：仓库发现、工作区状态、暂存、提交、分支、日志、Diff、Stash 与回滚。
//!
//! 常规操作走 `git2`；交互式 rebase 等复杂操作由上层回退到 git 命令行。

use std::path::{Path, PathBuf};

use git2::{
    BranchType, DiffFormat, DiffOptions, Oid, Repository, Sort, StashFlags, Status, StatusOptions,
};
use thiserror::Error;

/// Git 模块错误。
#[derive(Debug, Error)]
pub enum GitError {
    /// 底层 libgit2 错误。
    #[error(transparent)]
    Git(#[from] git2::Error),
    /// 路径不在仓库内。
    #[error("路径不在 Git 仓库内: {0}")]
    NotRepository(PathBuf),
}

/// 单个变更路径及其状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// 相对仓库根的路径（正斜杠）。
    pub path: PathBuf,
    /// 工作区与暂存区的原始状态位。
    pub status: Status,
}

impl Change {
    /// 由远端状态摘要构造（远端 Git 转发复用同一套 UI）。
    pub fn from_remote(
        path: impl Into<PathBuf>,
        letter: char,
        staged: bool,
        untracked: bool,
    ) -> Self {
        let status = if untracked {
            Status::WT_NEW
        } else {
            match letter {
                'A' => {
                    if staged {
                        Status::INDEX_NEW
                    } else {
                        Status::WT_NEW
                    }
                }
                'D' => {
                    if staged {
                        Status::INDEX_DELETED
                    } else {
                        Status::WT_DELETED
                    }
                }
                'R' => {
                    if staged {
                        Status::INDEX_RENAMED
                    } else {
                        Status::WT_RENAMED
                    }
                }
                'C' => Status::CONFLICTED,
                'M' => {
                    if staged {
                        Status::INDEX_MODIFIED
                    } else {
                        Status::WT_MODIFIED
                    }
                }
                _ => Status::WT_MODIFIED,
            }
        };
        Self {
            path: path.into(),
            status,
        }
    }

    /// 状态字母（IDEA 风格）：A 新增、M 修改、D 删除、R 重命名、U 未跟踪、C 冲突。
    pub fn letter(&self) -> char {
        let status = self.status;
        if status.is_conflicted() {
            return 'C';
        }
        if status.contains(Status::WT_NEW) || status.contains(Status::INDEX_NEW) {
            return 'A';
        }
        if status.contains(Status::WT_DELETED) || status.contains(Status::INDEX_DELETED) {
            return 'D';
        }
        if status.contains(Status::WT_RENAMED) || status.contains(Status::INDEX_RENAMED) {
            return 'R';
        }
        if status.contains(Status::WT_MODIFIED) || status.contains(Status::INDEX_MODIFIED) {
            return 'M';
        }
        '?'
    }

    /// 是否未跟踪（仅工作区新文件）。
    pub fn is_untracked(&self) -> bool {
        self.status.contains(Status::WT_NEW) && !self.status.contains(Status::INDEX_NEW)
    }

    /// 是否已暂存（索引中有变更）。
    pub fn staged(&self) -> bool {
        self.status.intersects(
            Status::INDEX_NEW
                | Status::INDEX_MODIFIED
                | Status::INDEX_DELETED
                | Status::INDEX_RENAMED,
        )
    }

    /// 是否有未暂存的工作区变更。
    pub fn unstaged(&self) -> bool {
        self.status.intersects(
            Status::WT_NEW | Status::WT_MODIFIED | Status::WT_DELETED | Status::WT_RENAMED,
        )
    }
}

/// 仓库摘要：根目录、分支与变更。
#[derive(Debug, Clone)]
pub struct RepoSnapshot {
    /// 工作区根目录。
    pub root: PathBuf,
    /// 当前分支名；分离头指针时为 `None`。
    pub head_branch: Option<String>,
    /// 当前变更列表。
    pub changes: Vec<Change>,
}

/// 分支信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchInfo {
    /// 分支名（标签时为标签名）。
    pub name: String,
    /// 是否远程分支。
    pub remote: bool,
    /// 是否当前分支。
    pub is_head: bool,
    /// 是否标签。
    pub tag: bool,
    /// 本地分支跟踪的上游引用（如 `origin/main`），无上游时为 `None`。
    pub upstream: Option<String>,
}

/// 提交摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    /// 短哈希（前 7 位）。
    pub id: String,
    /// 完整哈希。
    pub full_id: String,
    /// 提交信息第一行。
    pub summary: String,
    /// 作者名。
    pub author: String,
    /// 提交时间（Unix 秒）。
    pub time: i64,
    /// 父提交短哈希列表。
    pub parents: Vec<String>,
}

/// Diff 行类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    /// 上下文行。
    Context,
    /// 新增行。
    Added,
    /// 删除行。
    Removed,
    /// hunk 头。
    Hunk,
    /// 文件头。
    Header,
}

/// 单行 Diff。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    /// 行类型。
    pub kind: DiffLineKind,
    /// 旧文件行号（1 起，hunk 头为 0）。
    pub old_lineno: Option<u32>,
    /// 新文件行号（1 起）。
    pub new_lineno: Option<u32>,
    /// 行内容（不含前缀符号）。
    pub content: String,
}

/// 单文件 Diff 统计与行集合。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileDiff {
    /// 相对路径。
    pub path: PathBuf,
    /// 新增行数。
    pub additions: usize,
    /// 删除行数。
    pub deletions: usize,
    /// 差异行。
    pub lines: Vec<DiffLine>,
    /// 旧版本（HEAD）完整文本，供整文件并排视图与语法高亮使用。
    pub old_text: Option<String>,
    /// 新版本（工作区）完整文本。
    pub new_text: Option<String>,
    /// 旧版本（HEAD）短哈希。
    pub head_id: Option<String>,
}

fn open_repo(path: &Path) -> Result<Repository, GitError> {
    Repository::discover(path).map_err(|_| GitError::NotRepository(path.to_path_buf()))
}

fn status_options() -> StatusOptions {
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .renames_head_to_index(true)
        .renames_index_to_workdir(true);
    options
}

/// 打开仓库并读取摘要。
pub fn snapshot(path: impl AsRef<Path>) -> Result<RepoSnapshot, GitError> {
    let repo = open_repo(path.as_ref())?;
    Ok(snapshot_of(&repo))
}

fn snapshot_of(repo: &Repository) -> RepoSnapshot {
    let root = repo
        .workdir()
        .map_or_else(|| repo.path().to_path_buf(), Path::to_path_buf)
        .to_path_buf();
    let head_branch = repo
        .head()
        .ok()
        .filter(|head| head.is_branch())
        .and_then(|head| head.shorthand().ok().map(ToOwned::to_owned));

    let changes = repo
        .statuses(Some(&mut status_options()))
        .map(|statuses| {
            statuses
                .iter()
                .filter_map(|entry| {
                    let status = entry.status();
                    if status == Status::CURRENT {
                        return None;
                    }
                    let path = entry.path().ok()?;
                    Some(Change {
                        path: PathBuf::from(path.replace('\\', "/")),
                        status,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    RepoSnapshot {
        root,
        head_branch,
        changes,
    }
}

/// 暂存单个路径。
pub fn stage(path: impl AsRef<Path>, file: &str) -> Result<(), GitError> {
    let repo = open_repo(path.as_ref())?;
    let mut index = repo.index()?;
    let full = repo.workdir().unwrap_or(Path::new(".")).join(file);
    if full.exists() {
        index.add_path(Path::new(file))?;
    } else {
        index.remove_path(Path::new(file))?;
    }
    index.write()?;
    Ok(())
}

/// 取消暂存单个路径（回到 HEAD 的索引状态）。
pub fn unstage(path: impl AsRef<Path>, file: &str) -> Result<(), GitError> {
    let repo = open_repo(path.as_ref())?;
    match repo.head() {
        Ok(head) => {
            let commit = head.peel_to_commit()?;
            repo.reset_default(Some(commit.as_object()), [Path::new(file)])?;
        }
        Err(_) => {
            // 尚无提交：直接从索引移除，保留工作区文件
            let mut index = repo.index()?;
            index.remove_path(Path::new(file))?;
            index.write()?;
        }
    }
    Ok(())
}

/// 暂存全部变更。
pub fn stage_all(path: impl AsRef<Path>) -> Result<(), GitError> {
    let repo = open_repo(path.as_ref())?;
    let mut index = repo.index()?;
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None)?;
    // 同步删除
    let head_tree = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
    let mut opts = StatusOptions::new();
    opts.include_untracked(false);
    let statuses = repo.statuses(Some(&mut opts))?;
    for entry in statuses.iter() {
        if entry.status().contains(Status::WT_DELETED)
            && let Ok(p) = entry.path()
        {
            index.remove_path(Path::new(p))?;
        }
    }
    let _ = head_tree;
    index.write()?;
    Ok(())
}

/// 按勾选集合暂存指定文件（未勾选的变更从索引撤回到工作区状态）。返回暂存数量。
pub fn stage_selection(path: impl AsRef<Path>, files: &[String]) -> Result<usize, GitError> {
    let root = path.as_ref();
    let snapshot = snapshot(root)?;
    for change in &snapshot.changes {
        let rel = change.path.to_string_lossy().replace(['\\', '/'], "/");
        let selected = files.iter().any(|file| file == &rel);
        if selected {
            stage(root, &rel)?;
        } else if change.staged() {
            unstage(root, &rel)?;
        }
    }
    Ok(files.len())
}

/// 回退到 `git` 命令行执行复杂操作（交互式 rebase、pull/push/fetch 等）。
pub fn git_cli(path: impl AsRef<Path>, args: &[&str]) -> Result<String, GitError> {
    let repo = open_repo(path.as_ref())?;
    let root = repo
        .workdir()
        .map_or_else(|| repo.path().to_path_buf(), Path::to_path_buf);
    let output = std::process::Command::new("git")
        .current_dir(&root)
        .args(args)
        .output()
        .map_err(|err| git2::Error::from_str(&format!("执行 git 失败: {err}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(git2::Error::from_str(stderr.trim()).into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// 提交已暂存的变更，返回新提交哈希。
pub fn commit(path: impl AsRef<Path>, message: &str) -> Result<String, GitError> {
    commit_with(path, message, false)
}

/// 提交已暂存的变更；`amend` 为真时替换上一次提交（沿用其父提交）。
pub fn commit_with(path: impl AsRef<Path>, message: &str, amend: bool) -> Result<String, GitError> {
    let repo = open_repo(path.as_ref())?;
    let signature = repo
        .signature()
        .or_else(|_| git2::Signature::now("OpenStark", "openstark@localhost"))?;
    let mut index = repo.index()?;
    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;
    let head = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    let parents: Vec<git2::Commit> = if amend {
        head.iter()
            .flat_map(|commit| commit.parents().collect::<Vec<_>>())
            .collect()
    } else {
        head.iter().cloned().collect()
    };
    let parent_refs: Vec<&git2::Commit> = parents.iter().collect();
    // amend 时新提交的父提交是旧 HEAD 的父提交，不能直接走 libgit2 的 HEAD 更新校验，
    // 先创建提交再把当前分支引用指向它。
    let oid = if amend {
        let oid = repo.commit(None, &signature, &signature, message, &tree, &parent_refs)?;
        repo.head()?.set_target(oid, "amend")?;
        oid
    } else {
        repo.commit(
            Some("HEAD"),
            &signature,
            &signature,
            message,
            &tree,
            &parent_refs,
        )?
    };
    Ok(oid.to_string())
}

/// 提交信息样本：最近一次提交的说明（用于验证仓库可读）。
pub fn head_id(path: impl AsRef<Path>) -> Result<Option<String>, GitError> {
    let repo = open_repo(path.as_ref())?;
    Ok(repo
        .head()
        .ok()
        .map(|head| head.peel_to_commit().map(|c| c.id().to_string()))
        .transpose()?)
}

/// 列出本地、远程分支与标签（分支列表）。
pub fn branches(path: impl AsRef<Path>) -> Result<Vec<BranchInfo>, GitError> {
    let repo = open_repo(path.as_ref())?;
    let head_name = repo
        .head()
        .ok()
        .filter(|head| head.is_branch())
        .and_then(|head| head.shorthand().ok().map(ToOwned::to_owned));

    let mut result = Vec::new();
    for entry in repo.branches(None)? {
        let (branch, kind) = entry?;
        let Some(name) = branch.name().ok().map(ToOwned::to_owned) else {
            continue;
        };
        let upstream = branch
            .upstream()
            .ok()
            .and_then(|up| up.name().ok().map(ToOwned::to_owned));
        result.push(BranchInfo {
            is_head: kind == BranchType::Local && head_name.as_deref() == Some(name.as_str()),
            remote: kind == BranchType::Remote,
            name,
            tag: false,
            upstream,
        });
    }
    if let Ok(tags) = repo.tag_names(None) {
        for tag in tags.iter().flatten() {
            result.push(BranchInfo {
                name: tag.to_owned(),
                remote: false,
                is_head: false,
                tag: true,
                upstream: None,
            });
        }
    }
    result.sort_by(|a, b| {
        a.tag
            .cmp(&b.tag)
            .then_with(|| a.remote.cmp(&b.remote))
            .then_with(|| b.is_head.cmp(&a.is_head))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(result)
}

/// 切换到指定分支。
pub fn checkout_branch(path: impl AsRef<Path>, name: &str) -> Result<(), GitError> {
    let repo = open_repo(path.as_ref())?;
    let refname = if repo.find_branch(name, BranchType::Local).is_ok() {
        format!("refs/heads/{name}")
    } else {
        format!("refs/remotes/{name}")
    };
    let reference = repo.find_reference(&refname)?;
    let object = reference.peel(git2::ObjectType::Commit)?;
    repo.checkout_tree(&object, None)?;
    repo.set_head(&refname)?;
    Ok(())
}

/// 以指定提交为起点创建新分支并切换。
pub fn create_branch(path: impl AsRef<Path>, name: &str) -> Result<(), GitError> {
    let repo = open_repo(path.as_ref())?;
    let head = repo.head()?;
    let commit = head.peel_to_commit()?;
    repo.branch(name, &commit, false)?;
    repo.set_head(&format!("refs/heads/{name}"))?;
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))?;
    Ok(())
}

/// 把指定分支合并进当前分支，返回冲突文件列表（空表示干净合并）。
pub fn merge_branch(path: impl AsRef<Path>, name: &str) -> Result<Vec<PathBuf>, GitError> {
    let repo = open_repo(path.as_ref())?;
    let annotated = repo
        .refname_to_id(&format!("refs/heads/{name}"))
        .or_else(|_| repo.refname_to_id(&format!("refs/remotes/{name}")))?;
    let commit = repo.find_annotated_commit(annotated)?;
    let (analysis, _) = repo.merge_analysis(&[&commit])?;
    if analysis.is_up_to_date() {
        return Ok(Vec::new());
    }
    if analysis.is_fast_forward() {
        let mut head = repo.head()?;
        head.set_target(annotated, "fast-forward")?;
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))?;
        return Ok(Vec::new());
    }
    repo.merge(&[&commit], None, None)?;
    let mut opts = StatusOptions::new();
    opts.include_untracked(false);
    let statuses = repo.statuses(Some(&mut opts))?;
    let mut conflicts = Vec::new();
    for entry in statuses.iter() {
        if entry.status().contains(Status::CONFLICTED)
            && let Ok(p) = entry.path()
        {
            conflicts.push(PathBuf::from(p));
        }
    }
    Ok(conflicts)
}

/// 提交历史（从 HEAD 向前的第一父链，最多 `limit` 条）。
pub fn log(path: impl AsRef<Path>, limit: usize) -> Result<Vec<CommitInfo>, GitError> {
    let repo = open_repo(path.as_ref())?;
    let mut walk = repo.revwalk()?;
    if walk.push_head().is_err() {
        return Ok(Vec::new());
    }
    walk.set_sorting(Sort::TIME)?;
    let mut commits = Vec::new();
    for oid in walk.flatten().take(limit) {
        let Ok(commit) = repo.find_commit(oid) else {
            continue;
        };
        let summary = commit
            .summary()
            .ok()
            .flatten()
            .unwrap_or_default()
            .to_owned();
        let author = commit.author().name().unwrap_or_default().to_owned();
        let short = oid.to_string();
        commits.push(CommitInfo {
            id: short.chars().take(7).collect(),
            full_id: short,
            summary,
            author,
            time: commit.time().seconds(),
            parents: commit
                .parent_ids()
                .map(|pid| pid.to_string().chars().take(7).collect())
                .collect(),
        });
    }
    Ok(commits)
}

/// 单个文件 Diff 的最大行数（超出后截断，避免超大文件生成过多界面元素）。
pub const MAX_DIFF_LINES: usize = 5_000;

/// 计算单个文件相对 HEAD 的 Diff。
///
/// 已跟踪文件比较 HEAD 与工作区（含索引）；未跟踪文件把全部内容视为新增。
/// 超过 [`MAX_DIFF_LINES`] 行时截断。
pub fn file_diff(path: impl AsRef<Path>, file: &str) -> Result<FileDiff, GitError> {
    file_diff_with(path, file, false)
}

/// 计算单个文件相对 HEAD 的 Diff；`ignore_whitespace` 为真时忽略空白差异。
pub fn file_diff_with(
    path: impl AsRef<Path>,
    file: &str,
    ignore_whitespace: bool,
) -> Result<FileDiff, GitError> {
    let repo = open_repo(path.as_ref())?;
    let file = file.replace('\\', "/");
    let workdir = repo.workdir().unwrap_or(Path::new(".")).to_path_buf();
    let full_path = workdir.join(&file);

    let tracked = repo
        .head()
        .ok()
        .and_then(|head| head.peel_to_tree().ok())
        .and_then(|tree| tree.get_path(Path::new(&file)).ok())
        .is_some();

    let new_text = std::fs::read(&full_path)
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let head_id = repo
        .head()
        .ok()
        .and_then(|head| head.target())
        .map(|oid| oid.to_string().chars().take(8).collect::<String>());
    if !tracked {
        let mut diff = FileDiff {
            path: PathBuf::from(&file),
            old_text: Some(String::new()),
            new_text: new_text.clone(),
            head_id,
            ..Default::default()
        };
        if let Some(content) = &new_text {
            for (index, line) in content.lines().enumerate() {
                if index >= MAX_DIFF_LINES {
                    break;
                }
                diff.additions += 1;
                diff.lines.push(DiffLine {
                    kind: DiffLineKind::Added,
                    old_lineno: None,
                    new_lineno: Some(index as u32 + 1),
                    content: line.to_owned(),
                });
            }
        }
        return Ok(diff);
    }

    let head = repo.head()?;
    let old_text = head
        .peel_to_tree()
        .ok()
        .and_then(|tree| tree.get_path(Path::new(&file)).ok())
        .and_then(|entry| entry.to_object(&repo).ok())
        .and_then(|object| object.peel_to_blob().ok())
        .map(|blob| String::from_utf8_lossy(blob.content()).into_owned())
        .unwrap_or_default();
    let head_tree = head.peel_to_tree()?;
    let mut options = DiffOptions::new();
    let _ = options.pathspec(Path::new(&file));
    options.context_lines(3);
    if ignore_whitespace {
        options.ignore_whitespace(true);
    }
    let diff = repo.diff_tree_to_workdir_with_index(Some(&head_tree), Some(&mut options))?;
    let mut result = collect_diff(&diff, &file);
    result.old_text = Some(old_text);
    result.new_text = new_text;
    result.head_id = head_id;
    let _ = file;
    Ok(result)
}

fn collect_diff(diff: &git2::Diff, file: &str) -> FileDiff {
    let mut result = FileDiff {
        path: PathBuf::from(file),
        ..Default::default()
    };
    let _ = diff.print(DiffFormat::Patch, |_delta, _hunk, line| {
        let origin = line.origin();
        let content = String::from_utf8_lossy(line.content())
            .trim_end_matches(['\r', '\n'])
            .to_owned();
        let kind = match origin {
            '+' => {
                result.additions += 1;
                DiffLineKind::Added
            }
            '-' => {
                result.deletions += 1;
                DiffLineKind::Removed
            }
            'H' => DiffLineKind::Hunk,
            'F' => DiffLineKind::Header,
            _ => DiffLineKind::Context,
        };
        let old_lineno = line.old_lineno();
        let new_lineno = line.new_lineno();
        // 文件头（diff --git 等）跳过，仅保留 hunk 之后的正文
        if kind == DiffLineKind::Header {
            return true;
        }
        result.lines.push(DiffLine {
            kind,
            old_lineno,
            new_lineno,
            content,
        });
        true
    });
    result.lines.truncate(MAX_DIFF_LINES);
    result
}

/// 回滚工作区中单个文件的修改到 HEAD（未跟踪文件直接删除）。
pub fn rollback_file(path: impl AsRef<Path>, file: &str) -> Result<(), GitError> {
    let repo = open_repo(path.as_ref())?;
    let workdir = repo.workdir().unwrap_or(Path::new(".")).to_path_buf();
    let full = workdir.join(file);
    let tracked = repo
        .head()
        .ok()
        .and_then(|head| head.peel_to_tree().ok())
        .and_then(|tree| tree.get_path(Path::new(file)).ok())
        .is_some();
    if !tracked {
        if full.exists() {
            std::fs::remove_file(full)
                .map_err(|err| git2::Error::from_str(&format!("删除文件失败: {err}")))?;
        }
        return Ok(());
    }
    let mut builder = git2::build::CheckoutBuilder::new();
    let _ = builder.path(file);
    builder.force();
    builder.remove_untracked(false);
    repo.checkout_head(Some(&mut builder))?;
    Ok(())
}

/// Stash 条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashInfo {
    /// 序号（0 为最新）。
    pub index: usize,
    /// 说明。
    pub message: String,
}

/// 保存当前变更到 Stash，返回是否创建成功。
pub fn stash_save(path: impl AsRef<Path>, message: &str) -> Result<bool, GitError> {
    let mut repo = open_repo(path.as_ref())?;
    let signature = repo
        .signature()
        .or_else(|_| git2::Signature::now("OpenStark", "openstark@localhost"))?;
    let oid = repo.stash_save(&signature, message, Some(StashFlags::INCLUDE_UNTRACKED))?;
    let _ = oid;
    Ok(true)
}

/// 列出 Stash。
pub fn stash_list(path: impl AsRef<Path>) -> Result<Vec<StashInfo>, GitError> {
    let mut repo = open_repo(path.as_ref())?;
    let mut list = Vec::new();
    repo.stash_foreach(|index, message, _oid| {
        list.push(StashInfo {
            index,
            message: message.to_owned(),
        });
        true
    })?;
    Ok(list)
}

/// 应用指定序号的 Stash（保留），`pop` 为 true 时应用后删除。
pub fn stash_apply(path: impl AsRef<Path>, index: usize, pop: bool) -> Result<(), GitError> {
    let mut repo = open_repo(path.as_ref())?;
    let mut options = git2::StashApplyOptions::new();
    options.reinstantiate_index();
    let _ = options;
    if pop {
        repo.stash_pop(index, None)?;
    } else {
        repo.stash_apply(index, None)?;
    }
    Ok(())
}

/// 丢弃指定序号的 Stash。
pub fn stash_drop(path: impl AsRef<Path>, index: usize) -> Result<(), GitError> {
    let mut repo = open_repo(path.as_ref())?;
    repo.stash_drop(index)?;
    Ok(())
}

/// 提交文件列表（用于测试与调试）。
pub fn is_clean(path: impl AsRef<Path>) -> Result<bool, GitError> {
    let snapshot = snapshot(path)?;
    Ok(snapshot.changes.is_empty())
}

/// 解析提交哈希前缀（供 log 图使用）。
pub fn resolve_commit(path: impl AsRef<Path>, id: &str) -> Result<Oid, GitError> {
    let repo = open_repo(path.as_ref())?;
    Ok(repo.revparse_single(id)?.id())
}

/// Blame 单行结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameLine {
    /// 行号（1 起）。
    pub line: usize,
    /// 短提交哈希（前 7 位）。
    pub commit: String,
    /// 作者名。
    pub author: String,
    /// 提交时间（Unix 秒）。
    pub time: i64,
    /// 行内容（不含换行符）。
    pub content: String,
}

/// 交互式 rebase 的待办条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebaseTodo {
    /// 短哈希。
    pub id: String,
    /// 提交说明首行。
    pub summary: String,
    /// 动作：`pick` / `reword` / `drop` / `squash` / `fixup`。
    pub action: String,
}

/// 列出从 `upstream` 之后到 HEAD 的提交（供交互式 rebase 编辑）。
pub fn rebase_todo(path: impl AsRef<Path>, upstream: &str) -> Result<Vec<RebaseTodo>, GitError> {
    let repo = open_repo(path.as_ref())?;
    let base = repo.revparse_single(upstream)?.peel_to_commit()?;
    let head = repo.head()?.peel_to_commit()?;
    let mut walk = repo.revwalk()?;
    walk.push(head.id())?;
    walk.hide(base.id())?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::REVERSE)?;
    let mut todos = Vec::new();
    for oid in walk.flatten() {
        let Ok(commit) = repo.find_commit(oid) else {
            continue;
        };
        let summary = commit
            .summary()
            .ok()
            .flatten()
            .unwrap_or_default()
            .to_owned();
        todos.push(RebaseTodo {
            id: commit.id().to_string().chars().take(7).collect(),
            summary,
            action: "pick".into(),
        });
    }
    Ok(todos)
}

/// 执行非交互式变基到 `upstream`，返回冲突文件列表。
pub fn rebase(path: impl AsRef<Path>, upstream: &str) -> Result<Vec<PathBuf>, GitError> {
    let _ = git_cli(path.as_ref(), &["rebase", upstream])?;
    conflicts(path)
}

/// 按编辑后的待办表执行交互式 rebase：生成 `GIT_SEQUENCE_EDITOR` 脚本写入待办。
///
/// `upstream` 之后的提交按 `todos` 顺序（旧→新）写入 `pick` / `reword` / `drop` /
/// `squash` / `fixup`；提交说明保持原文（不打开交互编辑器）。
pub fn interactive_rebase(
    path: impl AsRef<Path>,
    upstream: &str,
    todos: &[RebaseTodo],
) -> Result<Vec<PathBuf>, GitError> {
    let repo = open_repo(path.as_ref())?;
    let root = repo
        .workdir()
        .map_or_else(|| repo.path().to_path_buf(), Path::to_path_buf);
    // 临时脚本放在仓库 git 目录内，避免写入系统临时目录
    let git_dir = repo.path().to_path_buf();
    let dir = git_dir.join(format!(
        "openstark-rebase-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir)
        .map_err(|err| git2::Error::from_str(&format!("创建临时目录失败: {err}")))?;
    let todo_path = dir.join("todo.txt");
    let script_path = dir.join("sequence-editor.sh");
    let mut body = String::new();
    for todo in todos {
        let action = match todo.action.as_str() {
            "reword" => "reword",
            "drop" => "drop",
            "squash" => "squash",
            "fixup" => "fixup",
            _ => "pick",
        };
        body.push_str(&format!("{action} {}\n", todo.id));
    }
    std::fs::write(&todo_path, body)
        .map_err(|err| git2::Error::from_str(&format!("写入 rebase 待办失败: {err}")))?;
    let script = format!("#!/bin/sh\ncp '{}' \"$1\"\n", todo_path.display());
    std::fs::write(&script_path, script)
        .map_err(|err| git2::Error::from_str(&format!("写入 rebase 脚本失败: {err}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755));
    }
    let output = std::process::Command::new("git")
        .current_dir(&root)
        .args(["rebase", "-i", upstream])
        .env(
            "GIT_SEQUENCE_EDITOR",
            format!("sh '{}'", script_path.display()),
        )
        .env("GIT_EDITOR", "true")
        .output()
        .map_err(|err| git2::Error::from_str(&format!("执行 git rebase 失败: {err}")))?;
    let _ = std::fs::remove_dir_all(&dir);
    if !output.status.success() {
        let found = conflicts(path)?;
        if !found.is_empty() {
            return Ok(found);
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(git2::Error::from_str(stderr.trim()).into());
    }
    Ok(Vec::new())
}

/// 继续正在进行的 rebase（`git rebase --continue`）。
pub fn rebase_continue(path: impl AsRef<Path>) -> Result<(), GitError> {
    let _ = git_cli(path.as_ref(), &["rebase", "--continue"])?;
    Ok(())
}

/// 中止正在进行的 rebase（`git rebase --abort`）。
pub fn rebase_abort(path: impl AsRef<Path>) -> Result<(), GitError> {
    let _ = git_cli(path.as_ref(), &["rebase", "--abort"])?;
    Ok(())
}

/// cherry-pick 指定提交，返回冲突文件列表。
pub fn cherry_pick(path: impl AsRef<Path>, id: &str) -> Result<Vec<PathBuf>, GitError> {
    let _ = git_cli(path.as_ref(), &["cherry-pick", "--no-edit", id])?;
    conflicts(path)
}

/// 当前仓库的冲突文件列表。
fn conflicts(path: impl AsRef<Path>) -> Result<Vec<PathBuf>, GitError> {
    let repo = open_repo(path.as_ref())?;
    let mut opts = StatusOptions::new();
    opts.include_untracked(false);
    let statuses = repo.statuses(Some(&mut opts))?;
    let mut result = Vec::new();
    for entry in statuses.iter() {
        if entry.status().contains(Status::CONFLICTED)
            && let Ok(p) = entry.path()
        {
            result.push(PathBuf::from(p));
        }
    }
    Ok(result)
}

/// 文件逐行 blame（工作区内容与 HEAD 对比）。
pub fn blame(path: impl AsRef<Path>, file: &str) -> Result<Vec<BlameLine>, GitError> {
    let repo = open_repo(path.as_ref())?;
    let blame = repo.blame_file(Path::new(file), None)?;
    let workdir = repo.workdir().unwrap_or(Path::new(".")).to_path_buf();
    let content = std::fs::read_to_string(workdir.join(file)).unwrap_or_default();
    let mut lines = Vec::new();
    for (index, line) in content.lines().enumerate() {
        let lineno = index + 1;
        let hunk = blame.get_line(lineno);
        let (commit, author, time) = match hunk {
            Some(hunk) => {
                let signature = hunk.final_signature();
                (
                    hunk.final_commit_id().to_string().chars().take(7).collect(),
                    signature
                        .as_ref()
                        .and_then(|sig| sig.name().ok())
                        .unwrap_or_default()
                        .to_owned(),
                    signature.map(|sig| sig.when().seconds()).unwrap_or(0),
                )
            }
            None => (String::new(), String::new(), 0),
        };
        lines.push(BlameLine {
            line: lineno,
            commit,
            author,
            time,
            content: line.to_owned(),
        });
    }
    Ok(lines)
}

/// 在提交历史中搜索（匹配说明、作者或哈希前缀），最多返回 `limit` 条。
pub fn search_log(
    path: impl AsRef<Path>,
    query: &str,
    limit: usize,
) -> Result<Vec<CommitInfo>, GitError> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return log(path, limit);
    }
    let repo = open_repo(path.as_ref())?;
    let mut walk = repo.revwalk()?;
    if walk.push_head().is_err() {
        return Ok(Vec::new());
    }
    walk.set_sorting(Sort::TIME)?;
    let mut commits = Vec::new();
    for oid in walk.flatten() {
        let Ok(commit) = repo.find_commit(oid) else {
            continue;
        };
        let summary = commit
            .summary()
            .ok()
            .flatten()
            .unwrap_or_default()
            .to_owned();
        let author = commit.author().name().unwrap_or_default().to_owned();
        let short: String = oid.to_string().chars().take(7).collect();
        let matches = summary.to_lowercase().contains(&needle)
            || author.to_lowercase().contains(&needle)
            || short.starts_with(&needle);
        if !matches {
            continue;
        }
        commits.push(CommitInfo {
            id: short,
            full_id: oid.to_string(),
            summary,
            author,
            time: commit.time().seconds(),
            parents: commit
                .parent_ids()
                .map(|pid| pid.to_string().chars().take(7).collect())
                .collect(),
        });
        if commits.len() >= limit {
            break;
        }
    }
    Ok(commits)
}

#[cfg(test)]
mod tests {
    use super::{
        DiffLineKind, branches, checkout_branch, commit, create_branch, file_diff, head_id, log,
        merge_branch, rollback_file, snapshot, stage, stage_all, stash_apply, stash_drop,
        stash_list, stash_save, unstage,
    };
    use git2::Repository;

    fn init_repo(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("openstark-git-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Repository::init(&dir).unwrap();
        // 测试仓库自带提交身份，避免依赖本机 git 全局配置（CI / 干净环境）
        {
            let mut config = repo.config().unwrap();
            config.set_str("user.name", "OpenStark").unwrap();
            config.set_str("user.email", "openstark@localhost").unwrap();
        }
        drop(repo);
        dir
    }

    fn normalized(text: &str) -> String {
        text.replace("\r\n", "\n")
    }

    fn commit_initial(dir: &std::path::Path, file: &str, content: &str) {
        std::fs::write(dir.join(file), content).unwrap();
        stage(dir, file).unwrap();
        commit(dir, "initial").unwrap();
    }

    #[test]
    fn stage_selection_only_stages_checked_files() {
        let dir = init_repo("selection");
        commit_initial(
            &dir, "a.txt", "one
",
        );
        std::fs::write(
            dir.join("a.txt"),
            "two
",
        )
        .unwrap();
        std::fs::write(
            dir.join("b.txt"),
            "bee
",
        )
        .unwrap();

        let count = super::stage_selection(&dir, &["a.txt".to_string()]).unwrap();
        assert_eq!(count, 1);
        let snap = snapshot(&dir).unwrap();
        let a = snap
            .changes
            .iter()
            .find(|c| c.path.ends_with("a.txt"))
            .unwrap();
        let b = snap
            .changes
            .iter()
            .find(|c| c.path.ends_with("b.txt"))
            .unwrap();
        assert!(a.staged());
        assert!(!b.staged());

        // 取消勾选后提交：仅包含勾选文件
        super::stage_selection(&dir, &[]).unwrap();
        let snap = snapshot(&dir).unwrap();
        assert!(snap.changes.iter().all(|c| !c.staged()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn git_cli_runs_status() {
        let dir = init_repo("cli");
        commit_initial(
            &dir, "a.txt", "one
",
        );
        let output = super::git_cli(&dir, &["status", "--short"]).unwrap();
        assert!(output.is_empty());
        std::fs::write(
            dir.join("a.txt"),
            "changed
",
        )
        .unwrap();
        let output = super::git_cli(&dir, &["status", "--short"]).unwrap();
        assert!(output.contains("a.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discovers_untracked_file() {
        let dir = init_repo("untracked");
        std::fs::write(dir.join("untracked.txt"), "x").unwrap();

        let snapshot = snapshot(&dir).unwrap();
        assert!(snapshot.root.ends_with(dir.file_name().unwrap()));
        let change = snapshot
            .changes
            .iter()
            .find(|c| c.path.ends_with("untracked.txt"))
            .expect("未跟踪文件应出现在变更列表");
        assert!(change.is_untracked());
        assert_eq!(change.letter(), 'A');

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_non_repository() {
        let dir = std::env::temp_dir().join(format!("openstark-git-norepo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let result = snapshot(&dir);
        assert!(result.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stage_commit_and_diff_round_trip() {
        let dir = init_repo("commit");
        commit_initial(&dir, "a.txt", "hello\n");

        std::fs::write(dir.join("a.txt"), "hello\nworld\n").unwrap();
        let snap = snapshot(&dir).unwrap();
        let change = snap
            .changes
            .iter()
            .find(|c| c.path.ends_with("a.txt"))
            .unwrap();
        assert!(!change.staged());
        assert!(change.unstaged());
        assert_eq!(change.letter(), 'M');

        let diff = file_diff(&dir, "a.txt").unwrap();
        assert_eq!(diff.additions, 1);
        assert_eq!(diff.deletions, 0);
        assert!(
            diff.lines
                .iter()
                .any(|line| { line.kind == DiffLineKind::Added && line.content == "world" })
        );

        stage(&dir, "a.txt").unwrap();
        let snap = snapshot(&dir).unwrap();
        assert!(snap.changes.iter().all(|c| c.staged()));

        unstage(&dir, "a.txt").unwrap();
        let snap = snapshot(&dir).unwrap();
        assert!(snap.changes.iter().any(|c| c.unstaged()));

        stage_all(&dir).unwrap();
        let id = commit(&dir, "add world").unwrap();
        assert_eq!(id.len(), 40);
        assert_eq!(head_id(&dir).unwrap().as_deref(), Some(id.as_str()));
        assert!(snapshot(&dir).unwrap().changes.is_empty());

        let history = log(&dir, 10).unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].summary, "add world");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn branches_merge_and_checkout() {
        let dir = init_repo("branch");
        commit_initial(&dir, "a.txt", "base\n");

        create_branch(&dir, "feature").unwrap();
        let names: Vec<String> = branches(&dir)
            .unwrap()
            .into_iter()
            .map(|b| b.name)
            .collect();
        assert!(names.contains(&"feature".to_string()));

        std::fs::write(dir.join("feature.txt"), "feature\n").unwrap();
        stage_all(&dir).unwrap();
        commit(&dir, "feature work").unwrap();

        let base = if names.iter().any(|name| name == "main") {
            "main"
        } else {
            "master"
        };
        checkout_branch(&dir, base).unwrap();
        assert!(!dir.join("feature.txt").exists());
        let conflicts = merge_branch(&dir, "feature").unwrap();
        assert!(conflicts.is_empty());
        assert!(dir.join("feature.txt").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn branches_include_tags_and_amend_replaces_head() {
        let dir = init_repo("tag-amend");
        commit_initial(
            &dir, "a.txt", "base
",
        );
        let head_before = head_id(&dir).unwrap().unwrap();

        {
            let repo = Repository::open(&dir).unwrap();
            let commit_obj = repo.head().unwrap().peel_to_commit().unwrap();
            repo.tag_lightweight("v1.0", commit_obj.as_object(), false)
                .unwrap();
        }

        let list = branches(&dir).unwrap();
        let tag = list.iter().find(|b| b.name == "v1.0").unwrap();
        assert!(tag.tag);
        assert!(!tag.remote);

        std::fs::write(
            dir.join("a.txt"),
            "base
amended
",
        )
        .unwrap();
        stage_all(&dir).unwrap();
        let new_id = super::commit_with(&dir, "amended message", true).unwrap();
        assert_ne!(new_id, head_before);
        assert_eq!(head_id(&dir).unwrap().as_deref(), Some(new_id.as_str()));
        let history = log(&dir, 10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].summary, "amended message");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_diff_can_ignore_whitespace() {
        let dir = init_repo("ignore-ws");
        commit_initial(
            &dir,
            "a.txt",
            "alpha
beta
",
        );
        std::fs::write(
            dir.join("a.txt"),
            "alpha  
beta
",
        )
        .unwrap();
        let normal = file_diff(&dir, "a.txt").unwrap();
        assert_eq!(normal.additions, 1);
        assert_eq!(normal.deletions, 1);
        let ignored = super::file_diff_with(&dir, "a.txt", true).unwrap();
        assert_eq!(ignored.additions, 0);
        assert_eq!(ignored.deletions, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_restores_head_or_removes_untracked() {
        let dir = init_repo("rollback");
        commit_initial(&dir, "a.txt", "original\n");

        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        rollback_file(&dir, "a.txt").unwrap();
        let text = normalized(&std::fs::read_to_string(dir.join("a.txt")).unwrap());
        assert_eq!(text, "original\n");

        std::fs::write(dir.join("new.txt"), "temp\n").unwrap();
        rollback_file(&dir, "new.txt").unwrap();
        assert!(!dir.join("new.txt").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stash_save_apply_and_drop() {
        let dir = init_repo("stash");
        commit_initial(&dir, "a.txt", "original\n");

        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        assert!(stash_save(&dir, "wip").unwrap());
        let text = normalized(&std::fs::read_to_string(dir.join("a.txt")).unwrap());
        assert_eq!(text, "original\n");

        let list = stash_list(&dir).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].message.contains("wip"));

        stash_apply(&dir, 0, false).unwrap();
        let text = normalized(&std::fs::read_to_string(dir.join("a.txt")).unwrap());
        assert_eq!(text, "changed\n");
        stash_drop(&dir, 0).unwrap();
        assert!(stash_list(&dir).unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn blame_attributes_lines_to_commits() {
        let dir = init_repo("blame");
        commit_initial(
            &dir, "a.txt", "one
two
",
        );
        std::fs::write(
            dir.join("a.txt"),
            "one
two
three
",
        )
        .unwrap();
        stage(&dir, "a.txt").unwrap();
        commit(&dir, "add three").unwrap();
        let lines = super::blame(&dir, "a.txt").unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].content, "one");
        assert_eq!(lines[2].content, "three");
        assert_ne!(lines[0].commit, lines[2].commit);
        assert!(!lines[2].author.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_log_matches_summary_and_author() {
        let dir = init_repo("search");
        commit_initial(
            &dir, "a.txt", "one
",
        );
        std::fs::write(
            dir.join("a.txt"),
            "two
",
        )
        .unwrap();
        stage_all(&dir).unwrap();
        commit(&dir, "fix parser crash").unwrap();
        let hits = super::search_log(&dir, "parser", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].summary, "fix parser crash");
        let none = super::search_log(&dir, "zzz-not-found", 10).unwrap();
        assert!(none.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cherry_pick_applies_commit_from_other_branch() {
        let dir = init_repo("cherry");
        commit_initial(
            &dir, "a.txt", "base
",
        );
        let base = if super::branches(&dir)
            .unwrap()
            .iter()
            .any(|b| b.name == "main")
        {
            "main"
        } else {
            "master"
        };
        create_branch(&dir, "feature").unwrap();
        std::fs::write(
            dir.join("feature.txt"),
            "feature
",
        )
        .unwrap();
        stage_all(&dir).unwrap();
        let picked = commit(&dir, "add feature file").unwrap();
        checkout_branch(&dir, base).unwrap();
        assert!(!dir.join("feature.txt").exists());
        let conflicts = super::cherry_pick(&dir, &picked).unwrap();
        assert!(conflicts.is_empty());
        assert!(dir.join("feature.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
