//! 全文搜索与替换：沿用 ripgrep 的 `ignore` 与 `grep-searcher` 内核，进程内调用。
//!
//! 支持按目录与 glob 过滤、区分大小写 / 正则 / 全词开关、取消令牌，以及结果替换。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use grep_matcher::Matcher;
use grep_regex::RegexMatcherBuilder;
use grep_searcher::Searcher;
use grep_searcher::sinks::UTF8;
use ignore::WalkBuilder;
use ignore::overrides::OverrideBuilder;
use thiserror::Error;

/// 搜索模块错误。
#[derive(Debug, Error)]
pub enum SearchError {
    /// 正则表达式无效。
    #[error("无效的正则表达式: {0}")]
    Regex(String),
    /// glob 过滤规则无效。
    #[error("无效的过滤规则: {0}")]
    Glob(String),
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
    /// 是否按正则表达式匹配。
    pub regex: bool,
    /// 是否全词匹配。
    pub whole_word: bool,
    /// 包含的 glob（如 `*.java`），空表示不过滤。
    pub include: Vec<String>,
    /// 排除的 glob（如 `target/**`）。
    pub exclude: Vec<String>,
    /// 限制在哪些相对目录内搜索，空表示整个根目录。
    pub directories: Vec<String>,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            case_sensitive: true,
            regex: false,
            whole_word: false,
            include: Vec::new(),
            // 工具私有目录默认排除（.openstark 与 .idea/.vscode 同性质）
            exclude: vec![".openstark/**".into()],
            directories: Vec::new(),
        }
    }
}

/// 单条命中：文件、行号（1 起）与整行文本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// 命中的文件路径。
    pub path: PathBuf,
    /// 行号（1 起）。
    pub line_number: u64,
    /// 命中的整行文本（不含换行符）。
    pub line: String,
    /// 行内命中区间（字节范围，相对 `line` 起点）。
    pub ranges: Vec<std::ops::Range<usize>>,
}

/// 求 `line` 内所有不重叠命中区间；无匹配返回空。
fn match_ranges(line: &str, matcher: &grep_regex::RegexMatcher) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let _ = matcher.find_iter(line.as_bytes(), |found| {
        ranges.push(found.start()..found.end());
        true
    });
    ranges
}

/// 取消令牌：搜索、替换过程中定期检查。
#[derive(Debug, Clone, Default)]
pub struct CancelFlag(Option<std::sync::Arc<AtomicBool>>);

impl CancelFlag {
    /// 创建一个新的取消令牌。
    pub fn new() -> Self {
        Self(Some(std::sync::Arc::new(AtomicBool::new(false))))
    }

    /// 请求取消。
    pub fn cancel(&self) {
        if let Some(flag) = &self.0 {
            flag.store(true, Ordering::Relaxed);
        }
    }

    /// 是否已取消。
    pub fn is_cancelled(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }
}

/// 把用户输入的模式编译为正则表达式文本。
pub fn build_pattern(pattern: &str, options: &SearchOptions) -> String {
    let mut escaped = if options.regex {
        pattern.to_owned()
    } else {
        escape_regex(pattern)
    };
    if options.whole_word {
        escaped = format!(r"\b(?:{escaped})\b");
    }
    escaped
}

fn escape_regex(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    for ch in pattern.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn build_matcher(
    pattern: &str,
    options: &SearchOptions,
) -> Result<grep_regex::RegexMatcher, SearchError> {
    let mut builder = RegexMatcherBuilder::new();
    builder
        .case_insensitive(!options.case_sensitive)
        .build(&build_pattern(pattern, options))
        .map_err(|err| SearchError::Regex(err.to_string()))
}

fn build_walker(dir: &Path, options: &SearchOptions) -> Result<ignore::Walk, SearchError> {
    let mut overrides = OverrideBuilder::new(dir);
    for pattern in &options.include {
        let pattern = if pattern.contains('/') {
            pattern.clone()
        } else {
            format!("**/{pattern}")
        };
        overrides
            .add(&pattern)
            .map_err(|err| SearchError::Glob(err.to_string()))?;
    }
    for pattern in &options.exclude {
        let pattern = if pattern.starts_with('!') {
            pattern.clone()
        } else {
            format!("!{pattern}")
        };
        overrides
            .add(&pattern)
            .map_err(|err| SearchError::Glob(err.to_string()))?;
    }
    let overrides = overrides
        .build()
        .map_err(|err| SearchError::Glob(err.to_string()))?;

    let mut builder = WalkBuilder::new(dir);
    builder.hidden(true).git_ignore(true).overrides(overrides);
    Ok(builder.build())
}

/// 在 `root` 下按 `.gitignore` 规则递归搜索内容。
///
/// 单文件读取失败会被跳过，不中断整体搜索；`cancel` 触发后尽快返回已找到的结果。
pub fn search(
    root: impl AsRef<Path>,
    pattern: &str,
    options: &SearchOptions,
) -> Result<Vec<SearchHit>, SearchError> {
    search_cancellable(root, pattern, options, &CancelFlag::default())
}

/// 单次搜索最多返回的命中条数，避免超大文件或宽泛模式耗尽内存。
pub const MAX_HITS: usize = 10_000;

/// 可取消的全文搜索。
pub fn search_cancellable(
    root: impl AsRef<Path>,
    pattern: &str,
    options: &SearchOptions,
    cancel: &CancelFlag,
) -> Result<Vec<SearchHit>, SearchError> {
    if pattern.is_empty() {
        return Ok(Vec::new());
    }
    let matcher = build_matcher(pattern, options)?;
    let root = root.as_ref();

    let mut hits = Vec::new();
    let mut searcher = Searcher::new();
    for dir in search_roots(root, options) {
        if cancel.is_cancelled() || hits.len() >= MAX_HITS {
            break;
        }
        let walker = build_walker(&dir, options)?;
        for entry in walker {
            if cancel.is_cancelled() || hits.len() >= MAX_HITS {
                break;
            }
            let entry = entry?;
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let path = entry.into_path();
            let mut file_hits = Vec::new();
            let existing = hits.len();
            let result = searcher.search_path(
                &matcher,
                &path,
                UTF8(|line_number, line| {
                    // 命中回调内检查取消与上限，大文件不会等到整文件扫完才停止
                    if cancel.is_cancelled() || existing + file_hits.len() >= MAX_HITS {
                        return Ok(false);
                    }
                    let text = line.trim_end_matches(['\r', '\n']).to_owned();
                    let ranges = match_ranges(&text, &matcher);
                    file_hits.push(SearchHit {
                        path: path.clone(),
                        line_number,
                        line: text,
                        ranges,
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
    }
    Ok(hits)
}

/// 单次文件名搜索最多返回的文件数。
pub const MAX_NAME_HITS: usize = 1_000;

/// 按文件名搜索：匹配文件名或工作区内的相对路径（正斜杠），遵循包含 / 排除规则与大小写、正则选项。
pub fn search_file_names(
    root: impl AsRef<Path>,
    pattern: &str,
    options: &SearchOptions,
    cancel: &CancelFlag,
) -> Result<Vec<PathBuf>, SearchError> {
    if pattern.is_empty() {
        return Ok(Vec::new());
    }
    let matcher = build_matcher(pattern, options)?;
    let root = root.as_ref();
    let mut names = Vec::new();
    for dir in search_roots(root, options) {
        if cancel.is_cancelled() || names.len() >= MAX_NAME_HITS {
            break;
        }
        for entry in build_walker(&dir, options)? {
            if cancel.is_cancelled() || names.len() >= MAX_NAME_HITS {
                break;
            }
            let entry = entry?;
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let path = entry.into_path();
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if matcher.is_match(relative.as_bytes()).unwrap_or(false) {
                names.push(path);
            }
        }
    }
    Ok(names)
}

/// 正则模式下按 `$1`、`${name}` 语法展开替换文本。
fn expand_replacement(
    matcher: &grep_regex::RegexMatcher,
    haystack: &str,
    m: grep_matcher::Match,
    replacement: &str,
) -> Option<String> {
    use grep_matcher::Captures as _;
    let mut caps = matcher.new_captures().ok()?;
    if !matcher
        .captures_at(haystack.as_bytes(), m.start(), &mut caps)
        .ok()?
    {
        return None;
    }
    let mut out = String::new();
    let mut chars = replacement.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '$' {
            out.push(ch);
            continue;
        }
        let next = chars.peek().copied();
        match next {
            Some('$') => {
                chars.next();
                out.push('$');
            }
            Some('{') => {
                chars.next();
                let mut name = String::new();
                for c in chars.by_ref() {
                    if c == '}' {
                        break;
                    }
                    if c == ':' {
                        // ${1:格式} 仅取编号部分
                        for c in chars.by_ref() {
                            if c == '}' {
                                break;
                            }
                        }
                        break;
                    }
                    name.push(c);
                }
                if let Ok(index) = name.parse::<usize>()
                    && let Some(group) = caps.get(index)
                {
                    out.push_str(&haystack[group.start()..group.end()]);
                }
            }
            Some(c) if c.is_ascii_digit() => {
                let mut index = 0usize;
                while let Some(&c) = chars.peek() {
                    if let Some(d) = c.to_digit(10) {
                        index = index * 10 + d as usize;
                        chars.next();
                    } else {
                        break;
                    }
                }
                if let Some(group) = caps.get(index) {
                    out.push_str(&haystack[group.start()..group.end()]);
                }
            }
            _ => out.push('$'),
        }
    }
    Some(out)
}

fn search_roots(root: &Path, options: &SearchOptions) -> Vec<PathBuf> {
    if options.directories.is_empty() {
        return vec![root.to_path_buf()];
    }
    options
        .directories
        .iter()
        .map(|directory| root.join(directory))
        .filter(|path| path.exists())
        .collect()
}

/// 单文件替换结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceHit {
    /// 被替换的文件。
    pub path: PathBuf,
    /// 该文件内替换的次数。
    pub count: usize,
}

/// 在 `root` 下搜索并替换，返回每个文件的替换次数。
///
/// `replacement` 中的 `$1`、`${1}` 等分组引用仅在正则模式下生效。
pub fn replace_all(
    root: impl AsRef<Path>,
    pattern: &str,
    replacement: &str,
    options: &SearchOptions,
    cancel: &CancelFlag,
) -> Result<Vec<ReplaceHit>, SearchError> {
    if pattern.is_empty() {
        return Ok(Vec::new());
    }
    let matcher = build_matcher(pattern, options)?;
    let root = root.as_ref();
    let mut results = Vec::new();

    for dir in search_roots(root, options) {
        if cancel.is_cancelled() {
            break;
        }
        let walker = build_walker(&dir, options)?;
        for entry in walker {
            if cancel.is_cancelled() {
                break;
            }
            let entry = entry?;
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let path = entry.into_path();
            let Ok(contents) = std::fs::read_to_string(&path) else {
                continue;
            };
            let mut updated = Vec::with_capacity(contents.len());
            let mut count = 0usize;
            let mut last_match = 0usize;
            let replaced = matcher.find_iter(contents.as_bytes(), |m| {
                let m_start = m.start();
                let m_end = m.end();
                updated.extend_from_slice(&contents.as_bytes()[last_match..m_start]);
                // 正则模式下解释 $1 等分组引用；字面模式按原样写入
                if options.regex {
                    if let Some(expanded) = expand_replacement(&matcher, &contents, m, replacement)
                    {
                        updated.extend_from_slice(expanded.as_bytes());
                    } else {
                        updated.extend_from_slice(replacement.as_bytes());
                    }
                } else {
                    updated.extend_from_slice(replacement.as_bytes());
                }
                last_match = m_end;
                count += 1;
                true
            });
            if replaced.is_err() || count == 0 {
                continue;
            }
            updated.extend_from_slice(&contents.as_bytes()[last_match..]);
            if updated == contents.as_bytes() {
                continue;
            }
            match std::fs::write(&path, &updated) {
                Ok(()) => results.push(ReplaceHit { path, count }),
                Err(_) => continue,
            }
        }
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::{
        CancelFlag, SearchOptions, build_pattern, replace_all, search, search_cancellable,
        search_file_names,
    };
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("openstark-search-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_matches_and_respects_case() {
        let dir = temp_dir("case");
        std::fs::write(dir.join("a.txt"), "alpha\nBeta\n").unwrap();

        let hits = search(&dir, "beta", &SearchOptions::default()).unwrap();
        assert!(hits.is_empty());

        let hits = search(
            &dir,
            "beta",
            &SearchOptions {
                case_sensitive: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line_number, 2);
        assert_eq!(hits[0].ranges.len(), 1);
        assert_eq!(&hits[0].line[hits[0].ranges[0].clone()], "Beta");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_names_match_name_and_relative_path() {
        let dir = temp_dir("names");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/OrderService.java"), "x").unwrap();
        std::fs::write(dir.join("src/other.txt"), "x").unwrap();

        let options = SearchOptions::default();
        let flag = CancelFlag::new();
        let names = search_file_names(&dir, "service", &options, &flag).unwrap();
        assert!(names.is_empty());

        let names = search_file_names(&dir, "Service", &options, &flag).unwrap();
        assert_eq!(names.len(), 1);
        assert!(names[0].ends_with("OrderService.java"));

        let names = search_file_names(&dir, "src/other", &options, &flag).unwrap();
        assert_eq!(names.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filters_by_include_glob_and_directory() {
        let dir = temp_dir("filter");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("gen")).unwrap();
        std::fs::write(dir.join("src/Main.java"), "class Main { int shared; }").unwrap();
        std::fs::write(dir.join("src/readme.txt"), "shared text").unwrap();
        std::fs::write(dir.join("gen/Gen.java"), "class Gen { int shared; }").unwrap();

        let options = SearchOptions {
            include: vec!["*.java".into()],
            directories: vec!["src".into()],
            ..Default::default()
        };
        let hits = search(&dir, "shared", &options).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].path.ends_with("Main.java"));

        let options = SearchOptions {
            exclude: vec!["gen/**".into()],
            ..Default::default()
        };
        let hits = search(&dir, "shared", &options).unwrap();
        assert!(hits.iter().any(|hit| hit.path.ends_with("Main.java")));
        assert!(!hits.iter().any(|hit| hit.path.ends_with("Gen.java")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn whole_word_and_regex_patterns() {
        let options = SearchOptions {
            whole_word: true,
            ..Default::default()
        };
        assert_eq!(build_pattern("cat", &options), r"\b(?:cat)\b");

        let dir = temp_dir("word");
        std::fs::write(dir.join("a.txt"), "cat\nconcatenate\n").unwrap();
        let hits = search(&dir, "cat", &options).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line_number, 1);

        let regex = SearchOptions {
            regex: true,
            ..Default::default()
        };
        let hits = search(&dir, r"^cat$", &regex).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line_number, 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_stops_search() {
        let dir = temp_dir("cancel");
        std::fs::write(dir.join("a.txt"), "needle\n").unwrap();
        let flag = CancelFlag::new();
        flag.cancel();
        let hits = search_cancellable(&dir, "needle", &SearchOptions::default(), &flag).unwrap();
        assert!(hits.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_inside_large_file_stops_early() {
        let dir = temp_dir("cancel-large");
        let mut content = String::new();
        for _ in 0..50_000 {
            content.push_str("needle line\n");
        }
        std::fs::write(dir.join("big.txt"), content).unwrap();
        let flag = CancelFlag::new();
        let flag_bg = flag.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(10));
            flag_bg.cancel();
        });
        let hits = search_cancellable(&dir, "needle", &SearchOptions::default(), &flag).unwrap();
        assert!(hits.len() < 50_000, "取消后应提前结束，实际 {}", hits.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hits_are_capped() {
        let dir = temp_dir("cap");
        let mut content = String::new();
        for _ in 0..(super::MAX_HITS + 100) {
            content.push_str("needle line\n");
        }
        std::fs::write(dir.join("big.txt"), content).unwrap();
        let hits = search(&dir, "needle", &SearchOptions::default()).unwrap();
        assert_eq!(hits.len(), super::MAX_HITS);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_all_rewrites_files() {
        let dir = temp_dir("replace");
        std::fs::write(dir.join("a.txt"), "old value\nold again\n").unwrap();
        std::fs::write(dir.join("b.txt"), "keep\n").unwrap();

        let results = replace_all(
            &dir,
            "old",
            "new",
            &SearchOptions::default(),
            &CancelFlag::new(),
        )
        .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].count, 2);
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "new value\nnew again\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("b.txt")).unwrap(),
            "keep\n"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
