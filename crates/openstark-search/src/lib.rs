//! 全文搜索：沿用 ripgrep 的 `ignore` 与 `grep-searcher` 内核，进程内调用。

use std::path::Path;

use grep_matcher::Matcher;
use grep_regex::RegexMatcherBuilder;
use grep_searcher::Searcher;
use grep_searcher::sinks::UTF8;
use ignore::WalkBuilder;
use thiserror::Error;

/// 搜索模块错误。
#[derive(Debug, Error)]
pub enum SearchError {
    /// 正则表达式无效。
    #[error("无效的正则表达式: {0}")]
    Regex(String),
    /// 遍历或读取文件失败。
    #[error(transparent)]
    Ignore(#[from] ignore::Error),
    /// 搜索过程 I/O 错误。
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// 搜索选项。
#[derive(Debug, Clone)]
pub struct SearchOptions {
    /// 是否区分大小写。
    pub case_sensitive: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            case_sensitive: true,
        }
    }
}

/// 单条命中：文件、行号（1 起）与整行文本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// 命中的文件路径。
    pub path: std::path::PathBuf,
    /// 行号（1 起）。
    pub line_number: u64,
    /// 命中的整行文本（不含换行符）。
    pub line: String,
}

/// 在 `root` 下按 `.gitignore` 规则递归搜索内容。
///
/// 单文件读取失败会被跳过，不中断整体搜索。
pub fn search(
    root: impl AsRef<Path>,
    pattern: &str,
    options: &SearchOptions,
) -> Result<Vec<SearchHit>, SearchError> {
    let mut builder = RegexMatcherBuilder::new();
    builder.case_insensitive(!options.case_sensitive);
    let pattern = builder
        .build(pattern)
        .map_err(|err| SearchError::Regex(err.to_string()))?;

    let mut hits = Vec::new();
    let walker = WalkBuilder::new(root.as_ref())
        .hidden(true)
        .git_ignore(true)
        .build();

    let mut searcher = Searcher::new();
    for entry in walker {
        let entry = entry?;
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.into_path();
        let mut file_hits = Vec::new();
        let result = searcher.search_path(
            &pattern,
            &path,
            UTF8(|line_number, line| {
                file_hits.push(SearchHit {
                    path: path.clone(),
                    line_number,
                    line: line.trim_end_matches(['\r', '\n']).to_owned(),
                });
                Ok(true)
            }),
        );
        match result {
            Ok(()) => hits.extend(file_hits),
            // 二进制文件或权限不足时跳过，不中断整个搜索
            Err(_) => continue,
        }
    }

    // 保证至少调用一次 matcher 使用，避免未使用导入告警
    let _ = || pattern.find(b"");
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::{SearchOptions, search};

    #[test]
    fn finds_matches_and_respects_case() {
        let dir =
            std::env::temp_dir().join(format!("openstark-search-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "alpha\nBeta\n").unwrap();

        let hits = search(&dir, "beta", &SearchOptions::default()).unwrap();
        assert!(hits.is_empty());

        let hits = search(
            &dir,
            "beta",
            &SearchOptions {
                case_sensitive: false,
            },
        )
        .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line_number, 2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
