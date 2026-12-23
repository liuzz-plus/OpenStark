//! 升级回滚备份：`<data>/rollback/<version>/`。
//!
//! 应用每次启动时会检查当前版本：若 `data/rollback/<version>/` 不存在则在首次运行时
//! 保存当前 `bin/` 的二进制快照；升级到新版本后，上一版的备份仍保留在 rollback 中，
//! 供用户停止应用后手动替换 `bin/` 回滚。每次只保留当前版本与上一版两份快照。

use std::fs;
use std::path::{Path, PathBuf};

/// 当前版本标识（版本号 + 构建哈希，与远端 agent 版本一致）。
pub fn current_version() -> String {
    format!(
        "{}+{}",
        env!("CARGO_PKG_VERSION"),
        env!("OPENSTARK_BUILD_HASH")
    )
}

/// 解析版本号比较用的 (major, minor, patch, build_hash)。
fn version_key(name: &str) -> (u64, u64, u64, String) {
    let (core, hash) = match name.split_once('+') {
        Some((core, hash)) => (core, hash.to_owned()),
        None => (name, String::new()),
    };
    let mut parts = core.split('.');
    let major = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    (major, minor, patch, hash)
}

/// 当前安装目录的二进制来源目录（安装布局为 `bin/`，开发布局为可执行文件目录）。
fn binary_dir(exe_dir: &Path) -> PathBuf {
    exe_dir.to_path_buf()
}

/// 需要备份的二进制文件名：安装布局备份 `bin/` 下全部文件；开发布局只备份两个可执行文件。
fn backup_candidates(exe_dir: &Path) -> Vec<PathBuf> {
    let is_bin = exe_dir
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "bin");
    if is_bin {
        let mut files: Vec<PathBuf> = fs::read_dir(exe_dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.path())
                    .filter(|path| path.is_file())
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        files
    } else {
        ["OpenStark.exe", "openstark-agent"]
            .iter()
            .map(|name| exe_dir.join(name))
            .filter(|path| path.is_file())
            .collect()
    }
}

/// 启动时准备回滚快照，并清理旧快照（保留当前版本与上一版）。
///
/// 返回当前主可执行文件目录（用于测试校验）。
pub fn prepare_rollback(data_dir: &Path, exe_dir: &Path) -> std::io::Result<()> {
    let rollback_root = data_dir.join("rollback");
    fs::create_dir_all(&rollback_root)?;
    let version = current_version();
    let current_dir = rollback_root.join(&version);

    // 当前版本首次运行：保存一份二进制快照
    if !current_dir.is_dir() {
        fs::create_dir_all(&current_dir)?;
        for source in backup_candidates(&binary_dir(exe_dir)) {
            if let Some(name) = source.file_name() {
                let target = current_dir.join(name);
                if fs::copy(&source, &target).is_err() {
                    let _ = fs::remove_file(&target);
                }
            }
        }
    }

    // 清理快照：按版本排序，保留当前版本与版本号最大的另一份快照（其它删除）
    let mut others: Vec<(PathBuf, (u64, u64, u64, String))> = fs::read_dir(&rollback_root)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            if name == version {
                None
            } else {
                Some((path, version_key(&name)))
            }
        })
        .collect();
    others.sort_by(|a, b| b.1.cmp(&a.1));
    // 版本号最大的另一份快照作为上一版（同为 0.1.0 不同构建哈希时也能保留最近构建）
    let previous = others.first().map(|(path, _)| path.clone());
    for (path, _) in others {
        if Some(&path) != previous.as_ref() {
            let _ = fs::remove_dir_all(path);
        }
    }
    Ok(())
}

/// 列出当前保留的回滚快照版本（按版本降序）。
#[cfg(test)]
pub fn rollback_versions(data_dir: &Path) -> Vec<String> {
    let root = data_dir.join("rollback");
    let Ok(read_dir) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut versions: Vec<String> = read_dir
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    versions.sort_by_key(|a| std::cmp::Reverse(version_key(a)));
    versions
}

#[cfg(test)]
mod tests {
    use super::{prepare_rollback, rollback_versions};
    use std::path::PathBuf;

    fn fixture(tag: &str) -> (PathBuf, PathBuf) {
        let base =
            std::env::temp_dir().join(format!("openstark-rollback-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let bin = base.join("bin");
        let data = base.join("data");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(bin.join("OpenStark.exe"), b"exe").unwrap();
        std::fs::write(bin.join("openstark-agent"), b"agent").unwrap();
        (base, bin)
    }

    #[test]
    fn first_run_creates_snapshot_and_prunes_old_versions() {
        let (base, bin) = fixture("snapshot");
        let data = base.join("data");
        // 预置两个旧版本快照，启动后应只保留上一版（比当前版本小且最新）
        std::fs::create_dir_all(data.join("rollback").join("0.1.0+aaaa")).unwrap();
        std::fs::create_dir_all(data.join("rollback").join("0.2.0+bbbb")).unwrap();
        std::fs::write(
            data.join("rollback")
                .join("0.2.0+bbbb")
                .join("OpenStark.exe"),
            b"old",
        )
        .unwrap();
        prepare_rollback(&data, &bin).unwrap();
        let versions = rollback_versions(&data);
        // 当前版本 + 上一版（0.2.0+bbbb），0.1.0 被清理
        assert_eq!(versions.len(), 2, "versions={versions:?}");
        assert!(
            versions
                .iter()
                .any(|v| v.starts_with(env!("CARGO_PKG_VERSION")))
        );
        assert!(versions.iter().any(|v| v == "0.2.0+bbbb"));
        let current = versions
            .iter()
            .find(|v| v.starts_with(env!("CARGO_PKG_VERSION")))
            .unwrap();
        assert!(
            data.join("rollback")
                .join(current)
                .join("OpenStark.exe")
                .is_file()
        );
        assert!(
            data.join("rollback")
                .join(current)
                .join("openstark-agent")
                .is_file()
        );
        // 再次运行不重复拷贝、不删除上一版
        prepare_rollback(&data, &bin).unwrap();
        assert_eq!(rollback_versions(&data).len(), 2);
        let _ = std::fs::remove_dir_all(&base);
    }
}
