//! 编辑器核心：文本缓冲与坐标换算。
//!
//! 文本存储先以 `ropey` 实现，封装在 [`TextBuffer`] 后面，便于后续替换为自研 rope。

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

/// 基于 `ropey` 的文本缓冲。
#[derive(Debug, Default, Clone)]
pub struct RopeBuffer {
    rope: Rope,
}

impl RopeBuffer {
    /// 从文本构造缓冲。
    pub fn new(text: &str) -> Self {
        Self {
            rope: Rope::from_str(text),
        }
    }

    /// 内部 rope 的只读引用。
    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    fn line_start_char(&self, line: usize) -> Option<usize> {
        if line >= self.rope.len_lines() {
            None
        } else {
            Some(self.rope.line_to_char(line))
        }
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
            let char = (line_start + char_index).min(self.rope.len_chars());
            self.rope.insert(char, text);
        }
    }

    fn delete(&mut self, line: usize, char_index: usize, count: usize) {
        if let Some(line_start) = self.line_start_char(line) {
            let start = (line_start + char_index).min(self.rope.len_chars());
            let end = (start + count).min(self.rope.len_chars());
            self.rope.remove(start..end);
        }
    }

    fn text(&self) -> String {
        self.rope.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{RopeBuffer, TextBuffer};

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
}
