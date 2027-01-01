//! OpenStark 设计 token：原型 v2 的亮色 / 暗色两套语义色。
//!
//! 取值与 `原型/v2/styles/tokens.css` 对应（`color-mix(in oklab, …)` 派生色按
//! gpui-component 的同名算法计算）；组件库主题由 `gpui-component` 管理，这里
//! 只提供外壳自绘需要的语义色。

use gpui::{Hsla, Rgba, black, rgb, rgba, white};
use gpui_component::Colorize as _;

/// 原型 v2 token 的 `color-mix(in oklab, a factor%, b)`；`b` 为 `Hsla` 时按 gpui 的转换取色。
fn mix_oklab(a: Rgba, factor: f32, b: impl Into<Hsla>) -> Hsla {
    let a: Hsla = a.into();
    let b = b.into();
    a.mix_oklab(b, factor)
}

/// 外壳自绘使用的语义色。
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// 主编辑区背景（`--bg`）。
    pub bg: Hsla,
    /// 画布层：工具栏、标签栏、状态栏、侧栏、设置导航（`--bg-subtle`）。
    pub side_bg: Hsla,
    /// 浮层、弹层、卡片背景（`--bg-raised`）。
    pub surface: Hsla,
    /// 内嵌底：输入框、分段控件轨道、代码块（`--bg-inset`）。
    pub surface2: Hsla,
    /// 选中行、激活项、按下态（`--bg-active`）。
    pub surface3: Hsla,
    /// 悬停底色（`--bg-hover`）。
    pub hover: Hsla,
    /// 分隔线、面板边框（`--border`）。
    pub border: Hsla,
    /// 浮层边框、输入框边框（`--border-strong`）。
    pub border_strong: Hsla,
    /// 主文字（`--fg`）。
    pub fg: Hsla,
    /// 次级文字、行号（`--fg-2`）。
    pub fg2: Hsla,
    /// 弱化文字、占位符（`--fg-muted`）。
    pub fg_muted: Hsla,
    /// 强调色种子（`--accent`，默认克莱因蓝）。
    pub accent: Hsla,
    /// 强调色作为文字时的取值（`--accent-text`）。
    pub accent_text: Hsla,
    /// 强调色浅底：标签选中、列表选中行（`--accent-soft`）。
    pub accent_soft: Hsla,
    /// 工具栏 / 侧栏 / 图标按钮选中项的蓝色着色底（`--accent-soft-strong`）。
    pub tint: Hsla,
    /// 错误、关闭按钮（`--danger`）。
    pub danger: Hsla,
    /// 新增、成功、诊断信息（`--success`）。
    pub success: Hsla,
    /// 警告、已修改、搜索命中（`--warn`）。
    pub warn: Hsla,
    /// Diff 新增行背景（`--diff-add-bg`）。
    pub diff_add_bg: Hsla,
    /// Diff 新增行行号区背景（`--diff-add-gutter`）。
    pub diff_add_gutter_bg: Hsla,
    /// Diff 删除行背景（`--diff-del-bg`）。
    pub diff_del_bg: Hsla,
    /// Diff 删除行行号区背景（`--diff-del-gutter`）。
    pub diff_del_gutter_bg: Hsla,
    /// Diff 修改行背景（`--diff-mod-bg`）。
    pub diff_mod_bg: Hsla,
    /// Diff 修改行行号区背景（`--diff-mod-gutter`）。
    pub diff_mod_gutter_bg: Hsla,
    /// Diff 修改行中间映射区与行内字符差异高亮背景。
    pub diff_mod_inline: Hsla,
    /// 查找命中背景（`--find-bg`）。
    pub find_bg: Hsla,
    /// 编辑器选区（`--select-bg`）。
    pub selection: Hsla,
    /// 模态遮罩（`--overlay-bg`）。
    pub overlay: Hsla,
    /// 树行 / 列表选中行底色（`--row-selected`）。
    pub row_selected: Hsla,
    /// 文件夹图标：普通 / 隐藏目录填充（`--folder-fill`）。
    pub folder_fill: Hsla,
    /// 文件夹图标：普通 / 隐藏目录描边（`--folder-stroke`）。
    pub folder_stroke: Hsla,
    /// 文件夹图标：源码根填充（`--folder-source-fill`）。
    pub folder_source_fill: Hsla,
    /// 文件夹图标：源码根描边（`--folder-source-stroke`）。
    pub folder_source_stroke: Hsla,
    /// 文件夹图标：测试根填充（`--folder-test-fill`）。
    pub folder_test_fill: Hsla,
    /// 文件夹图标：测试根描边（`--folder-test-stroke`）。
    pub folder_test_stroke: Hsla,
    /// 文件夹图标：排除目录填充（`--folder-excluded-fill`）。
    pub folder_excluded_fill: Hsla,
    /// 文件夹图标：排除目录描边（`--folder-excluded-stroke`）。
    pub folder_excluded_stroke: Hsla,
    /// Git：已修改 / 已跟踪新增（`--git-modified` / `--git-added`）。
    pub git_modified: Hsla,
    /// Git：已跟踪新增（`--git-added`）。
    pub git_added: Hsla,
    /// Git：未跟踪（`--git-untracked`）。
    pub git_untracked: Hsla,
    /// Git：删除（`--git-deleted`）。
    pub git_deleted: Hsla,
    /// Git：冲突（`--git-conflict`）。
    pub git_conflict: Hsla,
    /// Git：忽略（`--git-ignored`）。
    pub git_ignored: Hsla,
}

impl Palette {
    /// 暗色主题。
    pub fn dark() -> Self {
        let bg = rgb(0x1c1e24);
        let accent = rgb(0x002fa7);
        Self {
            bg: bg.into(),
            side_bg: rgb(0x1c1e24).into(),
            surface: rgb(0x23262d).into(),
            surface2: rgb(0x17191e).into(),
            surface3: rgb(0x303643).into(),
            hover: rgb(0x262a33).into(),
            border: rgb(0x2e323c).into(),
            border_strong: rgb(0x4a5160).into(),
            fg: rgb(0xeceef3).into(),
            fg2: rgb(0xbdc4d2).into(),
            fg_muted: rgb(0x7e8797).into(),
            accent: accent.into(),
            accent_text: mix_oklab(accent, 0.62, white()),
            accent_soft: mix_oklab(accent, 0.24, bg),
            tint: mix_oklab(accent, 0.34, bg),
            danger: rgb(0xf07a76).into(),
            success: rgb(0x5cc27a).into(),
            warn: rgb(0xe0a24a).into(),
            diff_add_bg: rgb(0x1f3527).into(),
            diff_add_gutter_bg: rgb(0x294634).into(),
            diff_del_bg: rgb(0x3a2222).into(),
            diff_del_gutter_bg: rgb(0x4e2d2d).into(),
            diff_mod_bg: mix_oklab(accent, 0.14, bg),
            diff_mod_gutter_bg: mix_oklab(accent, 0.24, bg),
            diff_mod_inline: mix_oklab(accent, 0.4, bg),
            find_bg: rgb(0x4d4215).into(),
            selection: mix_oklab(accent, 0.36, bg),
            overlay: rgba(0x0000008c).into(),
            row_selected: rgb(0x2a3140).into(),
            folder_fill: rgb(0x343b49).into(),
            folder_stroke: rgb(0x647086).into(),
            folder_source_fill: rgb(0x263449).into(),
            folder_source_stroke: rgb(0x6f9be6).into(),
            folder_test_fill: rgb(0x24382c).into(),
            folder_test_stroke: rgb(0x67ad79).into(),
            folder_excluded_fill: rgb(0x3a3220).into(),
            folder_excluded_stroke: rgb(0xd4a72c).into(),
            git_modified: rgb(0x5cc27a).into(),
            git_added: rgb(0x6bd08a).into(),
            git_untracked: rgb(0xf07a76).into(),
            git_deleted: rgb(0x9aa3b2).into(),
            git_conflict: rgb(0xf07a76).into(),
            git_ignored: rgb(0xe0b04a).into(),
        }
    }

    /// 亮色主题（默认）。
    pub fn light() -> Self {
        let bg = rgb(0xffffff);
        let accent = rgb(0x002fa7);
        Self {
            bg: bg.into(),
            side_bg: rgb(0xffffff).into(),
            surface: rgb(0xffffff).into(),
            surface2: rgb(0xeef1f6).into(),
            surface3: rgb(0xe8eefc).into(),
            hover: rgb(0xf4f6fc).into(),
            border: rgb(0xe1e7f3).into(),
            border_strong: rgb(0xc5d0e4).into(),
            fg: rgb(0x141a24).into(),
            fg2: rgb(0x465061).into(),
            fg_muted: rgb(0x7a879c).into(),
            accent: accent.into(),
            accent_text: mix_oklab(accent, 0.88, black()),
            accent_soft: mix_oklab(accent, 0.10, bg),
            tint: mix_oklab(accent, 0.16, bg),
            danger: rgb(0xc22b2b).into(),
            success: rgb(0x1a7f37).into(),
            warn: rgb(0x9a5b00).into(),
            diff_add_bg: rgb(0xdff3e4).into(),
            diff_add_gutter_bg: rgb(0xc4e6cd).into(),
            diff_del_bg: rgb(0xfbdfdd).into(),
            diff_del_gutter_bg: rgb(0xf0c2be).into(),
            diff_mod_bg: mix_oklab(accent, 0.07, bg),
            diff_mod_gutter_bg: mix_oklab(accent, 0.14, bg),
            diff_mod_inline: mix_oklab(accent, 0.32, bg),
            find_bg: rgb(0xffe9a3).into(),
            selection: mix_oklab(accent, 0.24, bg),
            overlay: rgba(0x141a2452).into(),
            row_selected: rgb(0xeef0f4).into(),
            folder_fill: rgb(0xeef0f4).into(),
            folder_stroke: rgb(0xb8bfca).into(),
            folder_source_fill: rgb(0xeef3fb).into(),
            folder_source_stroke: rgb(0x6f9be6).into(),
            folder_test_fill: rgb(0xeef6ef).into(),
            folder_test_stroke: rgb(0x67ad79).into(),
            folder_excluded_fill: rgb(0xfbf6e3).into(),
            folder_excluded_stroke: rgb(0xd4a72c).into(),
            git_modified: rgb(0x1a7f37).into(),
            git_added: rgb(0x15803d).into(),
            git_untracked: rgb(0xc22b2b).into(),
            git_deleted: rgb(0x7a879c).into(),
            git_conflict: rgb(0xc22b2b).into(),
            git_ignored: rgb(0x9a6700).into(),
        }
    }

    /// 按主题开关取色板。
    pub fn for_dark(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }
}

/// 编辑器当前行底色（原型 `.code .line.cur`：`color-mix(in oklab, var(--accent) 9%, var(--bg))`）。
pub fn active_line_background(dark: bool) -> Hsla {
    let bg = if dark { rgb(0x1c1e24) } else { rgb(0xffffff) };
    mix_oklab(rgb(0x002fa7), 0.09, bg)
}

/// 语法高亮色（原型 v2 `--syn-*` 与编辑器检查器样式）。
#[derive(Debug, Clone, Copy)]
pub struct SyntaxPalette {
    /// 关键字（`--syn-keyword`）。
    pub keyword: Hsla,
    /// 字符串（`--syn-string`）。
    pub string: Hsla,
    /// 数字（`--syn-number`）。
    pub number: Hsla,
    /// 类型、注解（`--syn-type`）。
    pub type_: Hsla,
    /// 函数、方法（`--syn-func`）。
    pub function: Hsla,
    /// 属性、键名（`--syn-prop`）。
    pub property: Hsla,
    /// 标签、HTML 元素（`--syn-tag`）。
    pub tag: Hsla,
    /// 标点、运算符（`--syn-punct`）。
    pub punct: Hsla,
    /// 注释（`--syn-comment`）。
    pub comment: Hsla,
}

impl Palette {
    /// 语法高亮色。
    pub fn syntax(&self, dark: bool) -> SyntaxPalette {
        if dark {
            SyntaxPalette {
                keyword: rgb(0xd98fd6).into(),
                string: rgb(0xf2a277).into(),
                number: rgb(0x7fb0f2).into(),
                type_: rgb(0x63c5d6).into(),
                function: rgb(0x86b4f5).into(),
                property: rgb(0xc39ae6).into(),
                tag: rgb(0xe5a76d).into(),
                punct: rgb(0x9aa2af).into(),
                comment: rgb(0x79818f).into(),
            }
        } else {
            SyntaxPalette {
                keyword: rgb(0x9a2c8f).into(),
                string: rgb(0xa63a14).into(),
                number: rgb(0x1155a3).into(),
                type_: rgb(0x0b6a7c).into(),
                function: rgb(0x1f4fa8).into(),
                property: rgb(0x6d3a9e).into(),
                tag: rgb(0x93430a).into(),
                punct: rgb(0x5b626d).into(),
                comment: rgb(0x7a818c).into(),
            }
        }
    }
}

/// 原型 v2 的语法高亮主题名称（亮色）。
pub const SYNTAX_THEME_LIGHT: &str = "OpenStark V2 Light";
/// 原型 v2 的语法高亮主题名称（暗色）。
pub const SYNTAX_THEME_DARK: &str = "OpenStark V2 Dark";

/// v2 语法高亮样式 JSON 体（`HighlightThemeStyle`，即 `highlight` 字段内容）。
fn syntax_style_json(dark: bool) -> String {
    let p = Palette::for_dark(dark);
    let s = p.syntax(dark);
    let c = |h: Hsla| h.to_hex();
    let (fg, bg, line_no, active_no, invisible) = if dark {
        ("#eceef3", "#1c1e24", "#7e8797", "#5e83cd", "#4a5160")
    } else {
        ("#141a24", "#ffffff", "#7a879c", "#00268c", "#c5d0e4")
    };
    let entries = [
        ("keyword", c(s.keyword)),
        ("function", c(s.function)),
        ("type", c(s.type_)),
        ("string", c(s.string)),
        ("string.escape", c(s.string)),
        ("string.regex", c(s.string)),
        ("string.special", c(s.string)),
        ("string.special.symbol", c(s.string)),
        ("number", c(s.number)),
        ("constant", c(s.number)),
        ("boolean", c(s.number)),
        ("property", c(s.property)),
        ("attribute", c(s.property)),
        ("tag", c(s.tag)),
        ("punctuation", c(s.punct)),
        ("punctuation.bracket", c(s.punct)),
        ("punctuation.delimiter", c(s.punct)),
        ("punctuation.list_marker", c(s.punct)),
        ("punctuation.special", c(s.punct)),
        ("operator", c(s.punct)),
        ("variable", fg.to_owned()),
        ("variable.special", c(s.property)),
        ("constructor", c(s.type_)),
        ("enum", c(s.type_)),
        ("variant", c(s.type_)),
        ("label", c(s.tag)),
        ("preproc", c(s.keyword)),
        ("hint", c(s.comment)),
        ("predictive", c(s.comment)),
        ("embedded", fg.to_owned()),
        ("title", c(s.function)),
        ("link_text", c(s.function)),
        ("link_uri", c(s.comment)),
        ("text.literal", c(s.string)),
        ("text.code.span", c(s.property)),
        ("tag.doctype", c(s.tag)),
        ("comment", c(s.comment)),
        ("comment.doc", c(s.comment)),
    ];
    let mut syn = String::new();
    for (index, (key, color)) in entries.iter().enumerate() {
        if index > 0 {
            syn.push(',');
        }
        // 原型 `.tok-c`：注释为斜体（`font-style: italic`）。
        if *key == "comment" || *key == "comment.doc" {
            syn.push_str(&format!(
                r#""{key}":{{"color":"{color}","font_style":"italic"}}"#
            ));
        } else {
            syn.push_str(&format!(r#""{key}":{{"color":"{color}"}}"#));
        }
    }
    syn.push_str(r#","emphasis":{"font_style":"italic"},"emphasis.strong":{"font_weight":700}"#);
    // 诊断状态色（原型 `.line.err/.warn/.info` 的波浪下划线色与行号圆点色）。
    let (err, warn, info, hint) = if dark {
        ("#f07a76", "#e0a24a", "#4a5160", "#7e8797")
    } else {
        ("#c22b2b", "#9a5b00", "#c5d0e4", "#7a879c")
    };
    format!(
        r#"{{"editor.foreground":"{fg}","editor.background":"{bg}","editor.line_number":"{line_no}","editor.active_line_number":"{active_no}","editor.invisible":"{invisible}","error":"{err}","warning":"{warn}","info":"{info}","hint":"{hint}","syntax":{{{syn}}}}}"#
    )
}

/// 取 v2 语法高亮主题（供无 `App` 上下文的 Diff 高亮使用）。
pub fn syntax_highlight_theme(
    dark: bool,
) -> std::sync::Arc<gpui_component::highlighter::HighlightTheme> {
    let (name, mode) = if dark {
        (SYNTAX_THEME_DARK, "dark")
    } else {
        (SYNTAX_THEME_LIGHT, "light")
    };
    let json = format!(
        r#"{{"name":"{name}","appearance":"{mode}","style":{}}}"#,
        syntax_style_json(dark)
    );
    serde_json::from_str(&json)
        .map(std::sync::Arc::new)
        .unwrap_or_else(|_| {
            if dark {
                gpui_component::highlighter::HighlightTheme::default_dark()
            } else {
                gpui_component::highlighter::HighlightTheme::default_light()
            }
        })
}
