//! 编辑器核心：文本缓冲、坐标换算与语言识别。
//!
//! 文本存储先以 `ropey` 实现，封装在 [`TextBuffer`] 后面，便于后续替换为自研 rope。

use std::path::Path;

use ropey::Rope;

/// 编辑器文本缓冲抽象。
///
/// 以行、列定位（列按 Unicode 字符计），不暴露底层 rope 实现。
pub trait TextBuffer {
    /// 总行数。
    fn line_count(&self) -> usize;
    /// 指定行（0 起）的内容，不含行尾换行符。
    fn line(&self, line: usize) -> String;
    /// 在指定行、列（0 起）插入文本。
    fn insert(&mut self, line: usize, char_index: usize, text: &str);
    /// 删除指定行、列（0 起）的 `count` 个字符。
    fn delete(&mut self, line: usize, char_index: usize, count: usize);
    /// 返回全文文本。
    fn text(&self) -> String;
}

/// 0 起的位置：行号与列号（列按 Unicode 标量计）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Position {
    /// 行号（0 起）。
    pub line: usize,
    /// 列号（0 起，按字符计）。
    pub column: usize,
}

impl Position {
    /// 构造位置。
    pub fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

/// 一次不可分割的文本编辑，用于撤销 / 重做。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// 起始字符偏移。
    pub start: usize,
    /// 被删除的文本。
    pub removed: String,
    /// 被插入的文本。
    pub inserted: String,
}

/// 基于 `ropey` 的文本缓冲，带撤销 / 重做历史与 UTF-8 / UTF-16 换算。
#[derive(Debug, Default, Clone)]
pub struct RopeBuffer {
    rope: Rope,
    undo_stack: Vec<Edit>,
    redo_stack: Vec<Edit>,
}

impl RopeBuffer {
    /// 从文本构造缓冲。
    pub fn new(text: &str) -> Self {
        Self {
            rope: Rope::from_str(text),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    /// 内部 rope 的只读引用。
    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    /// 字符总数。
    pub fn char_len(&self) -> usize {
        self.rope.len_chars()
    }

    /// 字节总数。
    pub fn byte_len(&self) -> usize {
        self.rope.len_bytes()
    }

    fn line_start_char(&self, line: usize) -> Option<usize> {
        if line >= self.rope.len_lines() {
            None
        } else {
            Some(self.rope.line_to_char(line))
        }
    }

    /// 字符偏移 → 行列（列按字符计）。
    pub fn char_to_position(&self, char_index: usize) -> Position {
        let char_index = char_index.min(self.rope.len_chars());
        let line = self.rope.char_to_line(char_index);
        let column = char_index - self.rope.line_to_char(line);
        Position { line, column }
    }

    /// 行列 → 字符偏移；越界时夹到文本末尾。
    pub fn position_to_char(&self, position: Position) -> usize {
        if position.line >= self.rope.len_lines() {
            return self.rope.len_chars();
        }
        let start = self.rope.line_to_char(position.line);
        let line_len = self.rope.line(position.line).len_chars();
        start + position.column.min(line_len)
    }

    /// 字符偏移 → UTF-16 代码单元偏移（LSP 坐标换算）。
    pub fn char_to_utf16(&self, char_index: usize) -> usize {
        let char_index = char_index.min(self.rope.len_chars());
        self.rope.char_to_utf16_cu(char_index)
    }

    /// UTF-16 代码单元偏移 → 字符偏移。
    pub fn utf16_to_char(&self, utf16_index: usize) -> usize {
        let max = self.rope.len_utf16_cu();
        self.rope.utf16_cu_to_char(utf16_index.min(max))
    }

    /// 行列（列按 UTF-16 单元计，LSP 坐标）→ 字符偏移。
    pub fn lsp_position_to_char(&self, line: usize, utf16_column: usize) -> usize {
        if line >= self.rope.len_lines() {
            return self.rope.len_chars();
        }
        let start = self.rope.line_to_char(line);
        let line_slice = self.rope.line(line);
        let column = line_slice.utf16_cu_to_char(utf16_column.min(line_slice.len_utf16_cu()));
        start + column
    }

    /// 字符偏移 → 行列（列按 UTF-16 单元计，LSP 坐标）。
    pub fn char_to_lsp_position(&self, char_index: usize) -> (usize, usize) {
        let char_index = char_index.min(self.rope.len_chars());
        let line = self.rope.char_to_line(char_index);
        let line_start = self.rope.line_to_char(line);
        let column = self.rope.slice(line_start..char_index).len_utf16_cu();
        (line, column)
    }

    /// 在字符偏移处插入文本，记入撤销历史。
    pub fn insert_text(&mut self, char_index: usize, text: &str) {
        let index = char_index.min(self.rope.len_chars());
        if text.is_empty() {
            return;
        }
        self.rope.insert(index, text);
        self.undo_stack.push(Edit {
            start: index,
            removed: String::new(),
            inserted: text.to_owned(),
        });
        self.redo_stack.clear();
    }

    /// 删除字符区间 `start..end`，记入撤销历史并返回被删除的文本。
    pub fn remove_range(&mut self, start: usize, end: usize) -> String {
        let len = self.rope.len_chars();
        let start = start.min(len);
        let end = end.min(len).max(start);
        if start == end {
            return String::new();
        }
        let removed = self.rope.slice(start..end).to_string();
        self.rope.remove(start..end);
        self.undo_stack.push(Edit {
            start,
            removed: removed.clone(),
            inserted: String::new(),
        });
        self.redo_stack.clear();
        removed
    }

    /// 用 `text` 替换字符区间 `start..end`（一次撤销记录）。
    pub fn replace_range(&mut self, start: usize, end: usize, text: &str) -> String {
        let len = self.rope.len_chars();
        let start = start.min(len);
        let end = end.min(len).max(start);
        let removed = self.rope.slice(start..end).to_string();
        if removed.is_empty() && text.is_empty() {
            return String::new();
        }
        self.rope.remove(start..end);
        self.rope.insert(start, text);
        self.undo_stack.push(Edit {
            start,
            removed: removed.clone(),
            inserted: text.to_owned(),
        });
        self.redo_stack.clear();
        removed
    }

    /// 撤销最近一次编辑，返回是否执行成功。
    pub fn undo(&mut self) -> bool {
        let Some(edit) = self.undo_stack.pop() else {
            return false;
        };
        let end = edit.start + edit.inserted.chars().count();
        self.rope.remove(edit.start..end.min(self.rope.len_chars()));
        self.rope.insert(edit.start, &edit.removed);
        self.redo_stack.push(edit);
        true
    }

    /// 重做最近撤销的编辑，返回是否执行成功。
    pub fn redo(&mut self) -> bool {
        let Some(edit) = self.redo_stack.pop() else {
            return false;
        };
        let end = edit.start + edit.removed.chars().count();
        self.rope.remove(edit.start..end.min(self.rope.len_chars()));
        self.rope.insert(edit.start, &edit.inserted);
        self.undo_stack.push(edit);
        true
    }

    /// 清空撤销 / 重做历史（保存后调用）。
    pub fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    /// 是否存在可撤销的编辑。
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// 是否存在可重做的编辑。
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}

impl TextBuffer for RopeBuffer {
    fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    fn line(&self, line: usize) -> String {
        self.rope.line(line).to_string()
    }

    fn insert(&mut self, line: usize, char_index: usize, text: &str) {
        if let Some(line_start) = self.line_start_char(line) {
            let index = (line_start + char_index).min(self.rope.len_chars());
            self.insert_text(index, text);
        }
    }

    fn delete(&mut self, line: usize, char_index: usize, count: usize) {
        if let Some(line_start) = self.line_start_char(line) {
            let start = (line_start + char_index).min(self.rope.len_chars());
            self.remove_range(start, start + count);
        }
    }

    fn text(&self) -> String {
        self.rope.to_string()
    }
}

/// 编辑器识别的语言种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LanguageKind {
    /// Java。
    Java,
    /// TypeScript。
    TypeScript,
    /// JavaScript。
    JavaScript,
    /// HTML。
    Html,
    /// CSS。
    Css,
    /// JSON。
    Json,
    /// XML。
    Xml,
    /// Markdown。
    Markdown,
    /// YAML。
    Yaml,
    /// TOML。
    Toml,
    /// 纯文本。
    Plain,
}

impl LanguageKind {
    /// 根据文件路径（扩展名或文件名）推断语言。
    pub fn from_path(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if matches!(name.as_str(), "pom.xml" | "build.xml" | "settings.xml") {
            return Self::Xml;
        }
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "java" => Self::Java,
            "ts" | "tsx" | "mts" | "cts" => Self::TypeScript,
            "js" | "jsx" | "mjs" | "cjs" => Self::JavaScript,
            "html" | "htm" => Self::Html,
            "css" | "scss" | "less" => Self::Css,
            "json" | "jsonc" => Self::Json,
            "xml" | "xsd" | "svg" | "pom" | "plist" | "csproj" => Self::Xml,
            "md" | "markdown" | "mdx" => Self::Markdown,
            "yml" | "yaml" => Self::Yaml,
            "toml" => Self::Toml,
            _ => Self::Plain,
        }
    }

    /// 传给 gpui-component 高亮器的语言名。
    pub fn highlighter_name(self) -> &'static str {
        match self {
            Self::Java => "java",
            Self::TypeScript => "typescript",
            Self::JavaScript => "javascript",
            Self::Html => "html",
            Self::Css => "css",
            Self::Json => "json",
            Self::Xml => "xml",
            Self::Markdown => "markdown",
            Self::Yaml => "yaml",
            Self::Toml => "toml",
            Self::Plain => "text",
        }
    }

    /// 状态栏显示的语言名。
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Java => "Java",
            Self::TypeScript => "TypeScript",
            Self::JavaScript => "JavaScript",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Json => "JSON",
            Self::Xml => "XML",
            Self::Markdown => "Markdown",
            Self::Yaml => "YAML",
            Self::Toml => "TOML",
            Self::Plain => "纯文本",
        }
    }

    /// 是否支持 LSP。
    pub fn lsp_language_id(self) -> Option<&'static str> {
        match self {
            Self::Java => Some("java"),
            Self::TypeScript => Some("typescript"),
            Self::JavaScript => Some("javascript"),
            Self::Html => Some("html"),
            Self::Css => Some("css"),
            Self::Json => Some("json"),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LanguageKind, Position, RopeBuffer, TextBuffer};

    #[test]
    fn insert_and_delete_round_trip() {
        let mut buffer = RopeBuffer::new("hello\nworld\n");
        assert_eq!(buffer.line_count(), 3);
        buffer.insert(0, 5, ", rust");
        assert_eq!(buffer.line(0), "hello, rust\n");
        buffer.delete(0, 5, 6);
        assert_eq!(buffer.text(), "hello\nworld\n");
    }

    #[test]
    fn insert_out_of_line_is_noop() {
        let mut buffer = RopeBuffer::new("abc");
        buffer.insert(9, 0, "x");
        assert_eq!(buffer.text(), "abc");
    }

    #[test]
    fn positions_and_utf16_offsets_round_trip() {
        let buffer = RopeBuffer::new("ab\n中文🎉x\n");
        assert_eq!(buffer.char_to_position(0), Position::new(0, 0));
        assert_eq!(buffer.char_to_position(3), Position::new(1, 0));
        assert_eq!(buffer.char_to_position(5), Position::new(1, 2));
        assert_eq!(buffer.position_to_char(Position::new(1, 4)), 7);

        // 中文每字 1 个 UTF-16 单元，🎉 占 2 个：行「中文🎉x」共 4 个 UTF-16 单元
        let emoji_char = buffer.lsp_position_to_char(1, 2);
        assert_eq!(emoji_char, 5);
        assert_eq!(buffer.char_to_lsp_position(emoji_char), (1, 2));
        let after_emoji = buffer.lsp_position_to_char(1, 4);
        assert_eq!(after_emoji, 6);
        assert_eq!(buffer.char_to_lsp_position(after_emoji), (1, 4));
        // UTF-16 偏移：第一行 3 个单元（含换行），中文 2 个，🎉 2 个
        assert_eq!(buffer.char_to_utf16(5), 5);
        assert_eq!(buffer.char_to_utf16(6), 7);
        assert_eq!(buffer.utf16_to_char(7), 6);
    }

    #[test]
    fn undo_and_redo_restore_text() {
        let mut buffer = RopeBuffer::new("line one\nline two");
        buffer.insert_text(4, " inserted");
        assert_eq!(buffer.text(), "line inserted one\nline two");
        buffer.replace_range(0, 4, "LINE");
        assert_eq!(buffer.text(), "LINE inserted one\nline two");

        assert!(buffer.undo());
        assert_eq!(buffer.text(), "line inserted one\nline two");
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "line one\nline two");
        assert!(!buffer.undo());

        assert!(buffer.redo());
        assert_eq!(buffer.text(), "line inserted one\nline two");
        assert!(buffer.redo());
        assert_eq!(buffer.text(), "LINE inserted one\nline two");
        assert!(!buffer.redo());
    }

    #[test]
    fn language_is_inferred_from_path() {
        assert_eq!(
            LanguageKind::from_path("OrderService.java"),
            LanguageKind::Java
        );
        assert_eq!(LanguageKind::from_path("pom.xml"), LanguageKind::Xml);
        assert_eq!(LanguageKind::from_path("app.tsx"), LanguageKind::TypeScript);
        assert_eq!(LanguageKind::from_path("README.md"), LanguageKind::Markdown);
        assert_eq!(LanguageKind::from_path("config.yml"), LanguageKind::Yaml);
        assert_eq!(LanguageKind::from_path("notes.txt"), LanguageKind::Plain);
        assert_eq!(LanguageKind::from_path("Settings.toml"), LanguageKind::Toml);
    }
}
