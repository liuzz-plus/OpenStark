//! Git 能力：仓库发现、工作区状态与变更列表。
//!
//! 常规操作走 `git2`；交互式 rebase 等复杂操作由上层回退到 git 命令行。

use std::path::{Path, PathBuf};

use git2::{Repository, Status, StatusOptions};
use thiserror::Error;

/// Git 模块错误。
#[derive(Debug, Error)]
pub enum GitError {
    /// 底层 libgit2 错误。
    #[error(transparent)]
    Git(#[from] git2::Error),
}

/// 单个变更路径及其状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// 相对仓库根的路径（正斜杠）。
    pub path: PathBuf,
    /// 工作区与暂存区的原始状态位。
    pub status: Status,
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

/// 打开仓库并读取摘要。
pub fn snapshot(path: impl AsRef<Path>) -> Result<RepoSnapshot, GitError> {
    let repo = Repository::discover(path)?;
    let root = repo
        .workdir()
        .map_or_else(|| repo.path().to_path_buf(), Path::to_path_buf);
    let head_branch = repo
        .head()
        .ok()
        .filter(|head| head.is_branch())
        .and_then(|head| head.shorthand().ok().map(ToOwned::to_owned));

    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    let statuses = repo.statuses(Some(&mut options))?;
    let changes = statuses
        .iter()
        .filter_map(|entry| {
            let status = entry.status();
            if status == Status::CURRENT {
                return None;
            }
            let path = entry.path().ok()?;
            Some(Change {
                path: PathBuf::from(path),
                status,
            })
        })
        .collect();

    Ok(RepoSnapshot {
        root,
        head_branch,
        changes,
    })
}

#[cfg(test)]
mod tests {
    use super::snapshot;
    use git2::Repository;

    #[test]
    fn discovers_untracked_file() {
        let dir = std::env::temp_dir().join(format!("openstark-git-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Repository::init(&dir).unwrap();
        drop(repo);
        std::fs::write(dir.join("untracked.txt"), "x").unwrap();

        let snapshot = snapshot(&dir).unwrap();
        assert!(snapshot.root.ends_with(dir.file_name().unwrap()));
        assert!(
            snapshot
                .changes
                .iter()
                .any(|c| c.path.ends_with("untracked.txt"))
        );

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
}
