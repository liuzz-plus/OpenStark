//! 远端 Git 操作（调用本机 `git` 命令行，不依赖 libgit2 的本地编译差异）。

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use crate::protocol::{
    RemoteBranch, RemoteChange, RemoteCommit, RemoteDiffLine, RemoteFileDiff, RemoteSnapshot,
    RemoteStash,
};

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|err| format!("执行 git 失败: {err}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// 读取仓库摘要（分支与状态）。
pub fn snapshot(root: &str) -> Result<Value, String> {
    let root_path = Path::new(root);
    let branch = git(root_path, &["rev-parse", "--abbrev-ref", "HEAD"])
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|name| !name.is_empty() && name != "HEAD");
    let status = git(root_path, &["status", "--porcelain=v1", "-b", "-uall"])?;
    let mut changes = Vec::new();
    for line in status.lines() {
        if line.starts_with("##") {
            continue;
        }
        if line.len() < 4 {
            continue;
        }
        let x = line.as_bytes()[0] as char;
        let y = line.as_bytes()[1] as char;
        if x == '?' && y == '?' {
            continue;
        }
        let staged = x != ' ' && x != '?';
        let untracked = x == '?' && y == '?';
        let letter = if untracked {
            'A'
        } else if x == 'D' || y == 'D' {
            'D'
        } else if x == 'R' || y == 'R' {
            'R'
        } else if x == 'A' || y == 'A' {
            'A'
        } else if x == 'M' || y == 'M' {
            'M'
        } else if x == 'U' || y == 'U' {
            'C'
        } else {
            '?'
        };
        let mut path = line[3..].trim().to_owned();
        if let Some((_, after)) = path.split_once(" -> ") {
            path = after.to_owned();
        }
        changes.push(RemoteChange {
            path,
            letter,
            staged,
            untracked,
        });
    }
    // 未跟踪文件在 porcelain 中为 `?? path`
    for line in status.lines() {
        if let Some(path) = line.strip_prefix("?? ") {
            changes.push(RemoteChange {
                path: path.trim().to_owned(),
                letter: 'A',
                staged: false,
                untracked: true,
            });
        }
    }
    let snapshot = RemoteSnapshot {
        root: root.to_owned(),
        head_branch: branch,
        changes,
    };
    serde_json::to_value(snapshot).map_err(|err| err.to_string())
}

/// 列出分支。
pub fn branches(root: &str) -> Result<Vec<RemoteBranch>, String> {
    let current = git(Path::new(root), &["rev-parse", "--abbrev-ref", "HEAD"])
        .unwrap_or_default()
        .trim()
        .to_owned();
    let local = git(
        Path::new(root),
        &["branch", "--format=%(refname:short)%09%(upstream:short)"],
    )?;
    let remote = git(
        Path::new(root),
        &["branch", "-r", "--format=%(refname:short)"],
    )?;
    let tags = git(Path::new(root), &["tag", "--list"]).unwrap_or_default();
    let mut out = Vec::new();
    for line in local.lines().map(str::trim).filter(|n| !n.is_empty()) {
        let (name, upstream) = match line.split_once('\t') {
            Some((name, upstream)) if !upstream.trim().is_empty() => {
                (name.trim(), Some(upstream.trim().to_owned()))
            }
            Some((name, _)) => (name.trim(), None),
            None => (line, None),
        };
        out.push(RemoteBranch {
            name: name.to_owned(),
            remote: false,
            is_head: name == current,
            tag: false,
            upstream,
        });
    }
    for name in remote
        .lines()
        .map(str::trim)
        .filter(|n| !n.is_empty() && !n.contains("/HEAD"))
    {
        out.push(RemoteBranch {
            name: name.to_owned(),
            remote: true,
            is_head: false,
            tag: false,
            upstream: None,
        });
    }
    for name in tags.lines().map(str::trim).filter(|n| !n.is_empty()) {
        out.push(RemoteBranch {
            name: name.to_owned(),
            remote: false,
            is_head: false,
            tag: true,
            upstream: None,
        });
    }
    Ok(out)
}

/// 提交日志。
pub fn log(root: &str, limit: usize) -> Result<Vec<RemoteCommit>, String> {
    let format = "%H%x1f%h%x1f%s%x1f%an%x1f%at%x1f%P";
    let output = git(
        Path::new(root),
        &[
            "log",
            &format!("--format={format}"),
            "-n",
            &limit.to_string(),
        ],
    )?;
    let mut commits = Vec::new();
    for line in output.lines() {
        let mut parts = line.split('\u{1f}');
        let full_id = parts.next().unwrap_or_default().to_owned();
        let id = parts.next().unwrap_or_default().to_owned();
        let summary = parts.next().unwrap_or_default().to_owned();
        let author = parts.next().unwrap_or_default().to_owned();
        let time: i64 = parts.next().unwrap_or_default().parse().unwrap_or(0);
        let parents = parts
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .map(|parent| parent.chars().take(7).collect())
            .collect();
        commits.push(RemoteCommit {
            id,
            full_id,
            summary,
            author,
            time,
            parents,
        });
    }
    Ok(commits)
}

/// 单文件 Diff（相对 HEAD）；`ignore_whitespace` 为真时忽略空白差异。
pub fn file_diff(
    root: &str,
    file: &str,
    ignore_whitespace: bool,
) -> Result<RemoteFileDiff, String> {
    let root_path = Path::new(root);
    let mut args = vec!["diff", "--no-color", "-U3"];
    if ignore_whitespace {
        args.push("-w");
    }
    args.extend(["HEAD", "--", file]);
    let output = git(root_path, &args);
    let (text, tracked) = match output {
        Ok(text) => (text, true),
        Err(_) => (String::new(), false),
    };
    let head_id = git(root_path, &["rev-parse", "--short=8", "HEAD"])
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    let new_text = std::fs::read(root_path.join(file))
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let old_text = git(root_path, &["show", &format!("HEAD:{file}")]).ok();
    let mut diff = RemoteFileDiff {
        path: file.to_owned(),
        additions: 0,
        deletions: 0,
        lines: Vec::new(),
        old_text: Some(old_text.unwrap_or_default()),
        new_text,
        head_id,
    };
    if !tracked {
        let full = root_path.join(file);
        if let Ok(content) = std::fs::read_to_string(&full) {
            for (index, line) in content.lines().enumerate() {
                if index >= 5_000 {
                    break;
                }
                diff.additions += 1;
                diff.lines.push(RemoteDiffLine {
                    kind: "added".into(),
                    old_lineno: None,
                    new_lineno: Some(index as u32 + 1),
                    content: line.to_owned(),
                });
            }
        }
        return Ok(diff);
    }
    for line in text.lines() {
        if line.starts_with("diff --git") || line.starts_with("index ") {
            continue;
        }
        if line.starts_with("--- ") || line.starts_with("+++ ") {
            continue;
        }
        if line.starts_with("@@") {
            diff.lines.push(RemoteDiffLine {
                kind: "hunk".into(),
                old_lineno: None,
                new_lineno: None,
                content: line.to_owned(),
            });
            continue;
        }
        let kind = match line.chars().next() {
            Some('+') => {
                diff.additions += 1;
                "added"
            }
            Some('-') => {
                diff.deletions += 1;
                "removed"
            }
            _ => "context",
        };
        diff.lines.push(RemoteDiffLine {
            kind: kind.into(),
            old_lineno: None,
            new_lineno: None,
            content: line.chars().skip(1).collect(),
        });
    }
    diff.lines.truncate(5_000);
    Ok(diff)
}

/// 执行 git 子命令。
pub fn cli(root: &str, args: &[String]) -> Result<String, String> {
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    git(Path::new(root), &refs)
}

/// 列出 stash。
pub fn stashes(root: &str) -> Result<Vec<RemoteStash>, String> {
    let output = git(Path::new(root), &["stash", "list", "--format=%gd%x1f%gs"])?;
    let mut out = Vec::new();
    for (index, line) in output.lines().enumerate() {
        let mut parts = line.split('\u{1f}');
        let _stash_ref = parts.next().unwrap_or_default();
        let message = parts.next().unwrap_or_default().to_owned();
        out.push(RemoteStash { index, message });
    }
    Ok(out)
}

/// 合并分支。
pub fn merge_branch(root: &str, name: &str) -> Result<Vec<String>, String> {
    git(Path::new(root), &["merge", "--no-edit", name])?;
    Ok(Vec::new())
}

/// 变更操作统一入口。
pub fn handle(method: &str, params: &Value) -> Result<Value, String> {
    let root = params
        .get("root")
        .and_then(Value::as_str)
        .ok_or_else(|| "缺少 root 参数".to_owned())?;
    match method {
        "git_snapshot" => snapshot(root),
        "git_branches" => serde_json::to_value(branches(root)?).map_err(|e| e.to_string()),
        "git_log" => {
            let limit = params.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
            serde_json::to_value(log(root, limit)?).map_err(|e| e.to_string())
        }
        "git_file_diff" => {
            let file = params
                .get("file")
                .and_then(Value::as_str)
                .ok_or_else(|| "缺少 file 参数".to_owned())?;
            let ignore_whitespace = params
                .get("ignore_whitespace")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            serde_json::to_value(file_diff(root, file, ignore_whitespace)?)
                .map_err(|e| e.to_string())
        }
        "git_cli" => {
            let args: Vec<String> = params
                .get("args")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            Ok(json!({"output": cli(root, &args)?}))
        }
        "git_stash_list" => serde_json::to_value(stashes(root)?).map_err(|e| e.to_string()),
        "git_stage" => {
            let file = params
                .get("file")
                .and_then(Value::as_str)
                .unwrap_or_default();
            git(Path::new(root), &["add", "--", file])?;
            Ok(json!(null))
        }
        "git_unstage" => {
            let file = params
                .get("file")
                .and_then(Value::as_str)
                .unwrap_or_default();
            git(Path::new(root), &["reset", "-q", "HEAD", "--", file])?;
            Ok(json!(null))
        }
        "git_stage_all" => {
            git(Path::new(root), &["add", "-A"])?;
            Ok(json!(null))
        }
        "git_stage_selection" => {
            let files: Vec<String> = params
                .get("files")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            git(Path::new(root), &["reset", "-q"])?;
            if !files.is_empty() {
                let mut args = vec!["add", "--"];
                args.extend(files.iter().map(String::as_str));
                git(Path::new(root), &args)?;
            }
            Ok(json!(null))
        }
        "git_commit" => {
            let message = params
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let amend = params
                .get("amend")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if amend {
                git(Path::new(root), &["commit", "--amend", "-m", message])?;
            } else {
                git(Path::new(root), &["commit", "-m", message])?;
            }
            Ok(json!(null))
        }
        "git_checkout" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            git(Path::new(root), &["checkout", name])?;
            Ok(json!(null))
        }
        "git_create_branch" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            git(Path::new(root), &["checkout", "-b", name])?;
            Ok(json!(null))
        }
        "git_merge" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let conflicts = merge_branch(root, name)?;
            Ok(json!({"conflicts": conflicts}))
        }
        "git_rollback_file" => {
            let file = params
                .get("file")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let tracked = git(Path::new(root), &["ls-files", "--error-unmatch", file]).is_ok();
            if tracked {
                git(Path::new(root), &["checkout", "--", file])?;
            } else {
                let full = Path::new(root).join(file);
                if full.exists() {
                    std::fs::remove_file(full).map_err(|e| e.to_string())?;
                }
            }
            Ok(json!(null))
        }
        "git_stash_save" => {
            let message = params
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("openstark wip");
            git(Path::new(root), &["stash", "push", "-u", "-m", message])?;
            Ok(json!(null))
        }
        "git_stash_apply" => {
            let index = params.get("index").and_then(Value::as_u64).unwrap_or(0);
            let pop = params.get("pop").and_then(Value::as_bool).unwrap_or(false);
            let stash_ref = format!("stash@{{{index}}}");
            if pop {
                git(Path::new(root), &["stash", "pop", &stash_ref])?;
            } else {
                git(Path::new(root), &["stash", "apply", &stash_ref])?;
            }
            Ok(json!(null))
        }
        "git_stash_drop" => {
            let index = params.get("index").and_then(Value::as_u64).unwrap_or(0);
            git(
                Path::new(root),
                &["stash", "drop", &format!("stash@{{{index}}}")],
            )?;
            Ok(json!(null))
        }
        _ => Err(format!("未知 git 方法: {method}")),
    }
}
