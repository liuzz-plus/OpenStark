//! Git 变更页的 IDEA 风格并排差异模型。
//!
//! 以 `similar` 对 HEAD 文本与工作区文本做行级比较，生成左右对齐的行：
//! 改动块保留上下文行，较长的未改动片段折叠为「N 行未改动」可展开行。

use std::collections::HashSet;
use std::ops::Range;

use gpui::{HighlightStyle, SharedString};
use openstark_git::FileDiff;
use similar::{DiffOp, TextDiff};

/// 改动块前后保留的上下文行数。
pub const DIFF_CONTEXT_LINES: usize = 3;
/// 少于该行数的未改动片段直接展示，不折叠。
pub const DIFF_MIN_FOLD_LINES: usize = 2;

/// 单侧（旧版本或新版本）的一行。
#[derive(Clone)]
pub struct DiffCell {
    /// 行号（1 起）。
    pub lineno: u32,
    /// 在对应侧文本中的行下标（0 起）。
    pub index: usize,
    /// 行文本。
    pub text: SharedString,
    /// 该行在原文中的字节范围（不含换行符）。
    pub range: Range<usize>,
}

/// 差异视图中的一行。
#[derive(Clone)]
pub enum GitDiffRow {
    /// 折叠的未改动片段。
    Fold {
        /// 折叠块序号（用于展开状态记忆）。
        id: usize,
        /// 该片段包含的行数。
        count: usize,
    },
    /// 未改动行（左右两侧同一行）。
    Unchanged {
        old_no: u32,
        new_no: u32,
        old_index: usize,
        new_index: usize,
        text: SharedString,
        /// 该行在新版本原文中的字节范围（不含换行符）。
        range: Range<usize>,
    },
    /// 改动行（旧/新可只在单侧有内容）。
    Change {
        old: Option<DiffCell>,
        new: Option<DiffCell>,
        /// 旧侧行内强调的字节范围。
        old_inline: Vec<Range<usize>>,
        /// 新侧行内强调的字节范围。
        new_inline: Vec<Range<usize>>,
    },
}

/// 统一视图中的一行。
#[derive(Clone)]
pub enum GitUnifiedRow {
    /// 折叠的未改动片段。
    Fold { id: usize, count: usize },
    /// 未改动行。
    Unchanged {
        old_no: u32,
        new_no: u32,
        old_index: usize,
        new_index: usize,
        text: SharedString,
        range: Range<usize>,
    },
    /// 删除行（仅旧侧）。
    Removed {
        old_no: u32,
        text: SharedString,
        old_index: usize,
        range: Range<usize>,
        inline: Vec<Range<usize>>,
    },
    /// 新增行（仅新侧）。
    Added {
        new_no: u32,
        text: SharedString,
        new_index: usize,
        range: Range<usize>,
        inline: Vec<Range<usize>>,
    },
}

/// 变更概览标记类型（两侧滚动条旁的变更分布）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DiffMark {
    /// 修改行。
    Modify,
    /// 新增行。
    Add,
    /// 删除行。
    Delete,
}

/// 一份文件的完整差异视图模型。
#[derive(Clone, Default)]
pub struct GitDiffView {
    /// 行列表。
    pub rows: Vec<GitDiffRow>,
    /// 每个改动块首行在 `rows` 中的下标（用于上下跳转）。
    pub change_rows: Vec<usize>,
    /// 改动块数量（「N 处差异」）。
    pub change_count: usize,
    /// 移动的代码块数量（「已移动 M 个代码块」）。
    pub moved_count: usize,
    /// 新增行数。
    pub additions: usize,
    /// 删除行数。
    pub deletions: usize,
    /// 折叠块数量。
    pub fold_count: usize,
    /// 统一视图行列表。
    pub unified: Vec<GitUnifiedRow>,
}

#[derive(Clone, Copy)]
enum Block {
    Equal {
        old_start: usize,
        new_start: usize,
        len: usize,
    },
    Change {
        old_start: usize,
        old_len: usize,
        new_start: usize,
        new_len: usize,
    },
}

/// 预计算的行级差异数据（展开/折叠只重建视图，不重新做文本比较）。
#[derive(Clone, Default)]
pub struct GitDiff {
    old_lines: Vec<String>,
    new_lines: Vec<String>,
    old_ranges: Vec<Range<usize>>,
    new_ranges: Vec<Range<usize>>,
    blocks: Vec<Block>,
    /// 新增行数。
    pub additions: usize,
    /// 删除行数。
    pub deletions: usize,
    /// 移动的代码块数量。
    pub moved_count: usize,
    old_highlights: Vec<Vec<(Range<usize>, HighlightStyle)>>,
    new_highlights: Vec<Vec<(Range<usize>, HighlightStyle)>>,
}

/// 按行切分文本，记录每行内容（不含换行符）与在原文中的字节范围。
fn split_lines(text: &str) -> (Vec<String>, Vec<Range<usize>>) {
    let mut lines = Vec::new();
    let mut ranges = Vec::new();
    let mut start = 0usize;
    for chunk in text.split_inclusive('\n') {
        let without_newline = chunk.strip_suffix('\n').unwrap_or(chunk);
        let content = without_newline
            .strip_suffix('\r')
            .unwrap_or(without_newline);
        let end = start + content.len();
        lines.push(content.to_owned());
        ranges.push(start..end);
        start += chunk.len();
    }
    (lines, ranges)
}

fn collect_blocks(old: &[String], new: &[String]) -> Vec<Block> {
    let old_texts: Vec<&str> = old.iter().map(String::as_str).collect();
    let new_texts: Vec<&str> = new.iter().map(String::as_str).collect();
    let diff = TextDiff::from_slices(&old_texts, &new_texts);
    let mut raw: Vec<Block> = Vec::new();
    for op in diff.ops() {
        match *op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } => raw.push(Block::Equal {
                old_start: old_index,
                new_start: new_index,
                len,
            }),
            DiffOp::Delete {
                old_index,
                old_len,
                new_index,
            } => raw.push(Block::Change {
                old_start: old_index,
                old_len,
                new_start: new_index,
                new_len: 0,
            }),
            DiffOp::Insert {
                old_index,
                new_index,
                new_len,
            } => raw.push(Block::Change {
                old_start: old_index,
                old_len: 0,
                new_start: new_index,
                new_len,
            }),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => raw.push(Block::Change {
                old_start: old_index,
                old_len,
                new_start: new_index,
                new_len,
            }),
        }
    }
    // 相邻的纯删除 + 纯插入合并为同一改动块（similar 会把替换拆成两个 op）。
    let mut blocks: Vec<Block> = Vec::new();
    for block in raw {
        let merged = match (blocks.last_mut(), block) {
            (
                Some(Block::Change {
                    old_len, new_len, ..
                }),
                Block::Change {
                    old_len: next_old_len,
                    new_len: next_new_len,
                    ..
                },
            ) if *new_len == 0 && next_old_len == 0 => {
                *new_len = next_new_len;
                true
            }
            _ => false,
        };
        if !merged {
            blocks.push(block);
        }
    }
    blocks
}

/// 对整段文本做 tree-sitter 语法高亮并拆到各行，范围相对各行文本。
fn line_highlights(
    text: &str,
    ranges: &[Range<usize>],
    language: &str,
    dark: bool,
) -> Vec<Vec<(Range<usize>, HighlightStyle)>> {
    let mut per_line: Vec<Vec<(Range<usize>, HighlightStyle)>> = vec![Vec::new(); ranges.len()];
    if language == "text" || text.is_empty() || text.len() > 2 * 1024 * 1024 {
        return per_line;
    }
    let mut highlighter = gpui_component::highlighter::SyntaxHighlighter::new(language);
    let rope = gpui_component::Rope::from_str(text);
    if !highlighter.update(None, &rope, None) {
        // 首次解析超时仍返回已解析的树；为空则无高亮。
    }
    let theme = if dark {
        gpui_component::highlighter::HighlightTheme::default_dark()
    } else {
        gpui_component::highlighter::HighlightTheme::default_light()
    };
    let styles = highlighter.styles(&(0..text.len()), &*theme);
    let mut line_ix = 0usize;
    for (range, style) in styles {
        // 跳过空范围（默认样式）。
        if range.start >= range.end {
            continue;
        }
        while line_ix < ranges.len() && ranges[line_ix].end <= range.start {
            line_ix += 1;
        }
        let mut ix = line_ix;
        while ix < ranges.len() && ranges[ix].start < range.end {
            let line = &ranges[ix];
            let start = range.start.max(line.start);
            let end = range.end.min(line.end);
            if start < end {
                // 裁剪到字符边界，避免文本整形 panic。
                let line_text = &text[line.clone()];
                let mut rel_start = start - line.start;
                let mut rel_end = end - line.start;
                while rel_start < rel_end && !line_text.is_char_boundary(rel_start) {
                    rel_start += 1;
                }
                while rel_end > rel_start && !line_text.is_char_boundary(rel_end) {
                    rel_end -= 1;
                }
                if rel_start < rel_end {
                    per_line[ix].push((rel_start..rel_end, style));
                }
            }
            if line.end <= range.end {
                ix += 1;
            } else {
                break;
            }
        }
    }
    per_line
}

impl GitDiff {
    /// 由文件 Diff 构建行级差异数据（含两侧按语言的语法高亮）。
    pub fn new(diff: &FileDiff, path: &str, dark: bool) -> Self {
        let old_text = diff.old_text.as_deref().unwrap_or("");
        let new_text = diff.new_text.as_deref().unwrap_or("");
        let (old_lines, old_ranges) = split_lines(old_text);
        let (new_lines, new_ranges) = split_lines(new_text);
        let blocks = collect_blocks(&old_lines, &new_lines);

        // 统计移动的代码块：删除块与别处的插入块文本一致。
        let mut removed_blocks: Vec<String> = Vec::new();
        let mut added_blocks: Vec<String> = Vec::new();
        for block in &blocks {
            if let Block::Change {
                old_start,
                old_len,
                new_start,
                new_len,
            } = *block
            {
                if old_len > 0 && new_len == 0 {
                    removed_blocks.push(old_lines[old_start..old_start + old_len].join("\n"));
                }
                if new_len > 0 && old_len == 0 {
                    added_blocks.push(new_lines[new_start..new_start + new_len].join("\n"));
                }
            }
        }
        let moved_count = removed_blocks
            .iter()
            .filter(|removed| {
                !removed.trim().is_empty()
                    && added_blocks
                        .iter()
                        .any(|added| added.as_str() == removed.as_str())
            })
            .count();

        let language = openstark_editor_core::LanguageKind::from_path(path).highlighter_name();
        let old_highlights = line_highlights(old_text, &old_ranges, language, dark);
        let new_highlights = line_highlights(new_text, &new_ranges, language, dark);
        Self {
            old_lines,
            new_lines,
            old_ranges,
            new_ranges,
            blocks,
            additions: diff.additions,
            deletions: diff.deletions,
            moved_count,
            old_highlights,
            new_highlights,
        }
    }

    /// 旧版本某行的语法高亮范围（相对该行文本）。
    pub fn old_line_highlights(&self, index: usize) -> &[(Range<usize>, HighlightStyle)] {
        self.old_highlights
            .get(index)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// 新版本某行的语法高亮范围（相对该行文本）。
    pub fn new_line_highlights(&self, index: usize) -> &[(Range<usize>, HighlightStyle)] {
        self.new_highlights
            .get(index)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// 取旧版本某行文本的字节范围。
    pub fn old_line_range(&self, index: usize) -> Range<usize> {
        self.old_ranges.get(index).cloned().unwrap_or(0..0)
    }

    /// 取新版本某行文本的字节范围。
    pub fn new_line_range(&self, index: usize) -> Range<usize> {
        self.new_ranges.get(index).cloned().unwrap_or(0..0)
    }

    /// 旧版本（HEAD）各行的字节范围。
    pub fn old_ranges(&self) -> &[Range<usize>] {
        &self.old_ranges
    }

    /// 新版本（工作区）各行的字节范围。
    pub fn new_ranges(&self) -> &[Range<usize>] {
        &self.new_ranges
    }

    /// 旧版本各行文本。
    pub fn old_lines(&self) -> &[String] {
        &self.old_lines
    }

    /// 新版本各行文本。
    pub fn new_lines(&self) -> &[String] {
        &self.new_lines
    }

    /// 变更块在全文中的位置分布（起始比例, 高度比例, 类型），供两侧滚动条的变更概览使用。
    pub fn overview_marks(&self) -> Vec<(f32, f32, DiffMark)> {
        let total = self.old_lines.len().max(self.new_lines.len()).max(1) as f32;
        let mut marks = Vec::new();
        for block in &self.blocks {
            if let Block::Change {
                old_start,
                old_len,
                new_start,
                new_len,
            } = *block
            {
                if old_len == 0 && new_len == 0 {
                    continue;
                }
                let (start, len, kind) = match (old_len > 0, new_len > 0) {
                    (true, true) => (new_start, new_len, DiffMark::Modify),
                    (false, true) => (new_start, new_len, DiffMark::Add),
                    (true, false) => (old_start, old_len, DiffMark::Delete),
                    _ => continue,
                };
                let start_frac = (start as f32 / total).clamp(0.0, 1.0);
                let span = (len as f32 / total).clamp(0.004, 1.0 - start_frac);
                marks.push((start_frac, span, kind));
            }
        }
        marks
    }

    /// 按当前折叠/展开状态生成差异视图行。
    pub fn view(&self, expanded: &HashSet<usize>, expand_all: bool) -> GitDiffView {
        let mut view = GitDiffView {
            additions: self.additions,
            deletions: self.deletions,
            moved_count: self.moved_count,
            ..Default::default()
        };
        let mut fold_id = 0usize;
        for (index, block) in self.blocks.iter().enumerate() {
            match *block {
                Block::Equal {
                    old_start,
                    new_start,
                    len,
                } => {
                    let prev_change = index > 0
                        && matches!(self.blocks.get(index - 1), Some(Block::Change { .. }));
                    let next_change =
                        matches!(self.blocks.get(index + 1), Some(Block::Change { .. }));
                    let before = if prev_change {
                        DIFF_CONTEXT_LINES.min(len)
                    } else {
                        0
                    };
                    let after = if next_change {
                        DIFF_CONTEXT_LINES.min(len.saturating_sub(before))
                    } else {
                        0
                    };
                    let hidden_end = len.saturating_sub(after);
                    let hidden_len = hidden_end.saturating_sub(before);
                    let foldable = hidden_len >= DIFF_MIN_FOLD_LINES;
                    let expand = foldable && (expand_all || expanded.contains(&fold_id));
                    for offset in 0..len {
                        if foldable && !expand && offset >= before && offset < hidden_end {
                            if offset == before {
                                view.rows.push(GitDiffRow::Fold {
                                    id: fold_id,
                                    count: hidden_len,
                                });
                                view.unified.push(GitUnifiedRow::Fold {
                                    id: fold_id,
                                    count: hidden_len,
                                });
                            }
                            continue;
                        }
                        let line_index = new_start + offset;
                        let old_index = old_start + offset;
                        let text = SharedString::from(self.new_lines[line_index].clone());
                        let range = self.new_ranges[line_index].clone();
                        view.unified.push(GitUnifiedRow::Unchanged {
                            old_no: (old_index + 1) as u32,
                            new_no: (line_index + 1) as u32,
                            old_index,
                            new_index: line_index,
                            text: text.clone(),
                            range: range.clone(),
                        });
                        view.rows.push(GitDiffRow::Unchanged {
                            old_no: (old_index + 1) as u32,
                            new_no: (line_index + 1) as u32,
                            old_index,
                            new_index: line_index,
                            text,
                            range,
                        });
                    }
                    if foldable {
                        fold_id += 1;
                    }
                }
                Block::Change {
                    old_start,
                    old_len,
                    new_start,
                    new_len,
                } => {
                    let rows = old_len.max(new_len);
                    let first_row = view.rows.len();
                    for offset in 0..rows {
                        let old_line = (offset < old_len).then(|| old_start + offset);
                        let new_line = (offset < new_len).then(|| new_start + offset);
                        let old = old_line.map(|line_index| DiffCell {
                            lineno: (line_index + 1) as u32,
                            index: line_index,
                            text: SharedString::from(self.old_lines[line_index].clone()),
                            range: self.old_ranges[line_index].clone(),
                        });
                        let new = new_line.map(|line_index| DiffCell {
                            lineno: (line_index + 1) as u32,
                            index: line_index,
                            text: SharedString::from(self.new_lines[line_index].clone()),
                            range: self.new_ranges[line_index].clone(),
                        });
                        let (old_inline, new_inline) = match (&old, &new) {
                            (Some(old_cell), Some(new_cell))
                                if old_cell.text.len() <= 400 && new_cell.text.len() <= 400 =>
                            {
                                inline_change_ranges(&old_cell.text, &new_cell.text)
                            }
                            _ => (Vec::new(), Vec::new()),
                        };
                        if let Some(old_cell) = &old {
                            view.unified.push(GitUnifiedRow::Removed {
                                old_no: old_cell.lineno,
                                text: old_cell.text.clone(),
                                old_index: old_cell.index,
                                range: old_cell.range.clone(),
                                inline: if new.is_some() {
                                    old_inline.clone()
                                } else {
                                    Vec::new()
                                },
                            });
                        }
                        if let Some(new_cell) = &new {
                            view.unified.push(GitUnifiedRow::Added {
                                new_no: new_cell.lineno,
                                text: new_cell.text.clone(),
                                new_index: new_cell.index,
                                range: new_cell.range.clone(),
                                inline: if old.is_some() {
                                    new_inline.clone()
                                } else {
                                    Vec::new()
                                },
                            });
                        }
                        view.rows.push(GitDiffRow::Change {
                            old,
                            new,
                            old_inline,
                            new_inline,
                        });
                    }
                    if rows > 0 {
                        view.change_rows.push(first_row);
                        view.change_count += 1;
                    }
                }
            }
        }
        view.fold_count = fold_id;
        view
    }
}

/// 计算改动行内字符级的差异片段：返回 (旧侧高亮字节范围, 新侧高亮字节范围)。
pub fn inline_change_ranges(old: &str, new: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let diff = TextDiff::from_chars(old, new);
    let mut old_ranges = Vec::new();
    let mut new_ranges = Vec::new();
    let mut old_pos = 0usize;
    let mut new_pos = 0usize;
    for change in diff.iter_all_changes() {
        let value = change.value();
        match change.tag() {
            similar::ChangeTag::Equal => {
                old_pos += value.len();
                new_pos += value.len();
            }
            similar::ChangeTag::Delete => {
                old_ranges.push(old_pos..old_pos + value.len());
                old_pos += value.len();
            }
            similar::ChangeTag::Insert => {
                new_ranges.push(new_pos..new_pos + value.len());
                new_pos += value.len();
            }
        }
    }
    fn merge(ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
        let mut merged: Vec<Range<usize>> = Vec::new();
        for range in ranges {
            if merged.last().is_some_and(|last| last.end == range.start) {
                if let Some(last) = merged.last_mut() {
                    last.end = range.end;
                }
            } else {
                merged.push(range);
            }
        }
        merged
    }
    (merge(old_ranges), merge(new_ranges))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openstark_git::FileDiff as GitFileDiff;

    fn make_diff(old: &str, new: &str) -> GitFileDiff {
        GitFileDiff {
            old_text: Some(old.to_owned()),
            new_text: Some(new.to_owned()),
            ..Default::default()
        }
    }

    #[test]
    fn folds_unchanged_runs_and_keeps_context() {
        let old: Vec<String> = (1..=20).map(|i| format!("line {i}")).collect();
        let mut new = old.clone();
        new[10] = "line 11 changed".to_owned();
        let diff = GitDiff::new(&make_diff(&old.join("\n"), &new.join("\n")), "a.txt", false);
        let view = diff.view(&HashSet::new(), false);
        assert_eq!(view.change_count, 1);
        assert_eq!(view.fold_count, 2);
        assert!(matches!(
            view.rows.first(),
            Some(GitDiffRow::Fold { count: 7, .. })
        ));
        assert!(matches!(
            view.rows.last(),
            Some(GitDiffRow::Fold { count: 6, .. })
        ));
        // 3 行上下文 + 删除行 + 新增行 + 3 行上下文 + 2 折叠行 = 9 行
        assert_eq!(view.rows.len(), 9);
    }

    #[test]
    fn expands_fold_when_requested() {
        let old: Vec<String> = (1..=20).map(|i| format!("line {i}")).collect();
        let mut new = old.clone();
        new[10] = "changed".to_owned();
        let diff = GitDiff::new(&make_diff(&old.join("\n"), &new.join("\n")), "a.txt", false);
        let collapsed = diff.view(&HashSet::new(), false);
        let expanded: HashSet<usize> = [0usize].into_iter().collect();
        let view = diff.view(&expanded, false);
        assert!(view.rows.len() > collapsed.rows.len());
        let all = diff.view(&HashSet::new(), true);
        assert!(all.rows.len() > view.rows.len());
        assert_eq!(all.fold_count, 2);
    }

    #[test]
    fn counts_changes_for_new_file() {
        let diff = GitDiff::new(
            &make_diff(
                "", "a
b
",
            ),
            "a.txt",
            false,
        );
        let view = diff.view(&HashSet::new(), true);
        assert_eq!(view.change_count, 1);
        assert_eq!(view.rows.len(), 2);
        assert_eq!(view.change_rows.len(), 1);
    }

    #[test]
    fn inline_ranges_mark_only_changed_chars() {
        let (old_ranges, new_ranges) = inline_change_ranges("width: 10px;", "width: 8px;");
        assert_eq!(old_ranges, vec![7..9]);
        assert_eq!(new_ranges, vec![7..8]);
    }
}
