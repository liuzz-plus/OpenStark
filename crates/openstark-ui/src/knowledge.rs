//! 知识库：`<data>/knowledge/` 下的 Markdown 笔记目录。
//!
//! 支持笔记浏览、新建/重命名/删除、双链 `[[页面名]]` 与反向链接、`#标签`、全文搜索。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// 一篇知识库笔记。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// 文件路径。
    pub path: PathBuf,
    /// 相对知识库根目录的路径（正斜杠）。
    pub relative: String,
    /// 标题（首个 `#` 标题，缺省为文件名）。
    pub title: String,
    /// 标签列表（`#标签` 语法，不含 `#`）。
    pub tags: Vec<String>,
    /// 原文。
    pub content: String,
}

/// 反向链接：哪些笔记引用了某篇笔记。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backlink {
    /// 来源笔记标题。
    pub from: String,
    /// 来源相对路径。
    pub from_relative: String,
}

/// 知识库列表条目（`knowledge/` 下的一级目录或默认根）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shelf {
    /// 显示名称。
    pub name: String,
    /// 相对 `knowledge/` 的目录（空串表示默认根目录）。
    pub relative: String,
    /// 笔记数量。
    pub note_count: usize,
}

/// 列出知识库：`knowledge/` 下的非隐藏子目录，以及根目录上的笔记（默认知识库）。
pub fn list_shelves(knowledge_root: &Path) -> Vec<Shelf> {
    let mut shelves = Vec::new();
    let mut root_count = 0usize;
    let Ok(read_dir) = std::fs::read_dir(knowledge_root) else {
        return shelves;
    };
    for entry in read_dir.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let note_count = KnowledgeBase::load(&path).notes.len();
            shelves.push(Shelf {
                name,
                relative: entry.file_name().to_string_lossy().replace('\\', "/"),
                note_count,
            });
        } else if name.to_ascii_lowercase().ends_with(".md") {
            root_count += 1;
        }
    }
    shelves.sort_by_key(|shelf| shelf.name.to_lowercase());
    if root_count > 0 || shelves.is_empty() {
        shelves.insert(
            0,
            Shelf {
                name: "默认知识库".into(),
                relative: String::new(),
                note_count: root_count,
            },
        );
    }
    shelves
}

/// 知识库快照：笔记列表、标签索引与反向链接。
#[derive(Debug, Clone, Default)]
pub struct KnowledgeBase {
    /// 根目录。
    pub root: PathBuf,
    /// 笔记（按标题排序）。
    pub notes: Vec<Note>,
    /// 标签 -> 笔记相对路径。
    pub tag_index: BTreeMap<String, Vec<String>>,
    /// 目标标题 -> 来源笔记。
    pub backlinks: BTreeMap<String, Vec<Backlink>>,
}

impl KnowledgeBase {
    /// 扫描知识库目录，加载全部 `.md` 笔记（含子目录）并构建索引。
    pub fn load(root: impl AsRef<Path>) -> Self {
        Self::load_with(root.as_ref(), true)
    }

    /// 只加载目录顶层的 `.md` 笔记（用于默认知识库，子目录视为独立知识库）。
    pub fn load_shallow(root: impl AsRef<Path>) -> Self {
        Self::load_with(root.as_ref(), false)
    }

    fn load_with(root: &Path, recursive: bool) -> Self {
        let root = root.to_path_buf();
        let mut notes = Vec::new();
        collect_notes(&root, &root, &mut notes, recursive);
        notes.sort_by_key(|note| note.title.to_lowercase());

        let mut tag_index: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut backlinks: BTreeMap<String, Vec<Backlink>> = BTreeMap::new();
        for note in &notes {
            for tag in &note.tags {
                tag_index
                    .entry(tag.clone())
                    .or_default()
                    .push(note.relative.clone());
            }
            for target in wikilinks(&note.content) {
                let entry = backlinks.entry(target).or_default();
                if !entry.iter().any(|item| item.from_relative == note.relative) {
                    entry.push(Backlink {
                        from: note.title.clone(),
                        from_relative: note.relative.clone(),
                    });
                }
            }
        }
        Self {
            root,
            notes,
            tag_index,
            backlinks,
        }
    }

    /// 按相对路径查找笔记。
    pub fn find(&self, relative: &str) -> Option<&Note> {
        self.notes.iter().find(|note| note.relative == relative)
    }

    /// 按标题查找笔记（双链跳转用，忽略大小写、空格与扩展名）。
    pub fn find_by_title(&self, title: &str) -> Option<&Note> {
        let normalized = normalize_title(title);
        self.notes
            .iter()
            .find(|note| normalize_title(&note.title) == normalized)
    }

    /// 按标签筛选笔记。
    pub fn notes_with_tag(&self, tag: &str) -> Vec<&Note> {
        let Some(relatives) = self.tag_index.get(tag) else {
            return Vec::new();
        };
        relatives
            .iter()
            .filter_map(|relative| self.find(relative))
            .collect()
    }

    /// 某篇笔记的反向链接。
    pub fn backlinks_for(&self, note: &Note) -> Vec<Backlink> {
        let key = normalize_title(&note.title);
        for (target, links) in &self.backlinks {
            if normalize_title(target) == key {
                return links.clone();
            }
        }
        Vec::new()
    }

    /// 知识库内全文搜索（标题 / 标签 / 正文），不区分大小写。
    pub fn search(&self, query: &str) -> Vec<SearchResult> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        for note in &self.notes {
            let title_hit = note.title.to_lowercase().contains(&needle);
            let tag_hit = note
                .tags
                .iter()
                .any(|tag| tag.to_lowercase().contains(&needle));
            let mut line_hits = Vec::new();
            for (index, line) in note.content.lines().enumerate() {
                if line.to_lowercase().contains(&needle) {
                    line_hits.push((index + 1, line.trim().to_owned()));
                }
            }
            if title_hit || tag_hit || !line_hits.is_empty() {
                results.push(SearchResult {
                    relative: note.relative.clone(),
                    title: note.title.clone(),
                    title_hit,
                    tag_hit,
                    lines: line_hits,
                });
            }
        }
        results
    }

    /// 新建笔记（标题或文件名），返回相对路径；同名时追加序号。
    pub fn create_note(&self, name: &str) -> std::io::Result<String> {
        let base = sanitize_name(name);
        let base = base
            .trim_end_matches(".md")
            .trim_end_matches(".MD")
            .to_owned();
        let mut relative = format!("{base}.md");
        let mut counter = 2;
        while self.root.join(&relative).exists() {
            relative = format!("{base} {counter}.md");
            counter += 1;
        }
        let path = self.root.join(&relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, format!("# {base}\n\n"))?;
        Ok(relative)
    }

    /// 重命名笔记，返回新相对路径；首个 `#` 标题与旧文件名一致时同步改写。
    pub fn rename_note(&self, relative: &str, new_name: &str) -> std::io::Result<String> {
        let base = sanitize_name(new_name);
        let base = base
            .trim_end_matches(".md")
            .trim_end_matches(".MD")
            .to_owned();
        let parent = Path::new(relative)
            .parent()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let new_relative = if parent.is_empty() {
            format!("{base}.md")
        } else {
            format!("{parent}/{base}.md")
        };
        let source = self.root.join(relative);
        let target = self.root.join(&new_relative);
        if target.exists() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("笔记已存在: {new_relative}"),
            ));
        }
        let old_stem = Path::new(relative)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Ok(content) = std::fs::read_to_string(&source) {
            let mut lines: Vec<String> = content.lines().map(ToOwned::to_owned).collect();
            let mut rewritten = false;
            for line in lines.iter_mut() {
                let trimmed = line.trim();
                if let Some(heading) = trimmed.strip_prefix("# ") {
                    if heading.trim() == old_stem {
                        *line = format!("# {base}");
                        rewritten = true;
                    }
                    break;
                }
                if !trimmed.is_empty() && !trimmed.starts_with('#') {
                    break;
                }
            }
            if rewritten {
                let mut text = lines.join("\n");
                if content.ends_with('\n') {
                    text.push('\n');
                }
                std::fs::write(&target, text)?;
                std::fs::remove_file(&source)?;
                return Ok(new_relative);
            }
        }
        std::fs::rename(source, target)?;
        Ok(new_relative)
    }

    /// 删除笔记。
    pub fn delete_note(&self, relative: &str) -> std::io::Result<()> {
        std::fs::remove_file(self.root.join(relative))
    }
}

/// 递归复制目录内容到 `dest`（`dest` 不存在时创建）。
pub fn copy_dir_all(source: &Path, dest: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let path = entry.path();
        let target = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&path, &target)?;
        } else {
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

/// 备份整个知识库目录到 `dest`（复制 `<knowledge>/` 下全部内容）。
pub fn backup_knowledge(root: &Path, dest: &Path) -> std::io::Result<()> {
    if !root.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("知识库目录不存在: {}", root.display()),
        ));
    }
    if dest.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("目标已存在: {}", dest.display()),
        ));
    }
    copy_dir_all(root, dest)
}

/// 单条知识库搜索结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    /// 相对路径。
    pub relative: String,
    /// 标题。
    pub title: String,
    /// 是否命中标题。
    pub title_hit: bool,
    /// 是否命中标签。
    pub tag_hit: bool,
    /// 命中的正文行（行号 1 起, 文本）。
    pub lines: Vec<(usize, String)>,
}

/// 提取文本中的双链目标（`[[页面名]]`，支持 `[[页面名|显示文本]]`）。
pub fn wikilinks(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = content;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            break;
        };
        let inner = &after[..end];
        if !inner.contains('\n') && inner.len() <= 200 {
            let target = inner.split('|').next().unwrap_or(inner).trim();
            if !target.is_empty() {
                out.push(target.to_owned());
            }
        }
        rest = &after[end + 2..];
    }
    out
}

/// 提取 `#标签`（跳过行内代码、围栏代码块与标题的 `# ` 开头）。
pub fn extract_tags(content: &str) -> Vec<String> {
    let mut tags = BTreeSet::new();
    let mut in_code = false;
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code || trimmed.starts_with('#') && trimmed.starts_with("# ") {
            continue;
        }
        let chars: Vec<(usize, char)> = trimmed.char_indices().collect();
        for (position, &(index, ch)) in chars.iter().enumerate() {
            if ch != '#' {
                continue;
            }
            let prev = index
                .checked_sub(1)
                .and_then(|previous| trimmed.get(previous..index)?.chars().next_back());
            if let Some(prev) = prev
                && (prev.is_alphanumeric() || prev == '_')
            {
                continue;
            }
            let mut tag = String::new();
            for &(_, c) in chars.iter().skip(position + 1) {
                if c.is_alphanumeric() || c == '_' || c == '-' || c == '/' {
                    tag.push(c);
                } else {
                    break;
                }
            }
            if !tag.is_empty() && tag.chars().any(|c| c.is_alphabetic()) {
                tags.insert(tag);
            }
        }
    }
    tags.into_iter().collect()
}

fn normalize_title(title: &str) -> String {
    title
        .trim()
        .trim_end_matches(".md")
        .trim_end_matches(".MD")
        .to_lowercase()
        .replace(' ', "")
}

fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "未命名".into()
    } else {
        trimmed.to_owned()
    }
}

fn collect_notes(root: &Path, dir: &Path, notes: &mut Vec<Note>, recursive: bool) {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = read_dir.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            if recursive {
                collect_notes(root, &path, notes, recursive);
            }
            continue;
        }
        if !name.to_ascii_lowercase().ends_with(".md") {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let relative = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| name.clone());
        let title = note_title(&content).unwrap_or_else(|| {
            name.trim_end_matches(".md")
                .trim_end_matches(".MD")
                .to_owned()
        });
        let tags = extract_tags(&content);
        notes.push(Note {
            path,
            relative,
            title,
            tags,
            content,
        });
    }
}

fn note_title(content: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(title) = trimmed.strip_prefix("# ") {
            let title = title.trim();
            if !title.is_empty() {
                return Some(title.to_owned());
            }
        }
    }
    None
}

/// 从笔记列表生成反向链接索引（供测试）。
pub fn backlink_map(notes: &[Note]) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for note in notes {
        for target in wikilinks(&note.content) {
            map.entry(normalize_title(&target))
                .or_default()
                .push(note.relative.clone());
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::{KnowledgeBase, extract_tags, wikilinks};
    use std::path::PathBuf;

    fn fixture(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("openstark-knowledge-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("projects")).unwrap();
        std::fs::write(
            dir.join("index.md"),
            "# 索引\n\n参见 [[订单超时方案]] 与 [[Spring 事务]]。\n\n#java #spring\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("projects/订单超时方案.md"),
            "# 订单超时方案\n\n## 背景\n未支付订单 30 分钟关闭。\n\n#java\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("projects/spring-tx.md"),
            "# Spring 事务\n\n传播行为说明。\n\n#spring\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn loads_notes_tags_and_backlinks() {
        let dir = fixture("load");
        let kb = KnowledgeBase::load(&dir);
        assert_eq!(kb.notes.len(), 3);
        assert!(kb.find_by_title("订单超时方案").is_some());
        assert!(kb.find_by_title("spring 事务").is_some());
        assert_eq!(kb.notes_with_tag("java").len(), 2);
        assert_eq!(kb.tag_index.len(), 2);

        let index = kb.find("index.md").unwrap();
        assert!(kb.backlinks_for(index).is_empty());

        let target = kb.find("projects/订单超时方案.md").unwrap();
        let backlinks = kb.backlinks_for(target);
        assert_eq!(backlinks.len(), 1);
        assert_eq!(backlinks[0].from, "索引");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wikilinks_and_tags_parse() {
        let links = wikilinks("a [[页面]] b [[页面|别名]] c [[A/B]]");
        assert_eq!(links, vec!["页面", "页面", "A/B"]);
        let tags = extract_tags("#java #spring-boot\n正文 #tag 和 url#frag\n```\n#code\n```");
        assert!(tags.contains(&"java".to_string()));
        assert!(tags.contains(&"spring-boot".to_string()));
        assert!(tags.contains(&"tag".to_string()));
        assert!(!tags.contains(&"code".to_string()));
    }

    #[test]
    fn search_and_crud() {
        let dir = fixture("crud");
        let kb = KnowledgeBase::load(&dir);
        let results = kb.search("订单");
        assert_eq!(results.len(), 2);
        assert!(results.iter().any(|result| result.title_hit));

        let created = kb.create_note("新笔记").unwrap();
        assert_eq!(created, "新笔记.md");
        let kb = KnowledgeBase::load(&dir);
        assert!(kb.find_by_title("新笔记").is_some());

        let renamed = kb.rename_note("新笔记.md", "改名笔记").unwrap();
        assert_eq!(renamed, "改名笔记.md");
        let kb = KnowledgeBase::load(&dir);
        assert!(kb.find_by_title("改名笔记").is_some());

        kb.delete_note("改名笔记.md").unwrap();
        assert!(!dir.join("改名笔记.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
