//! OpenStark 设计 token：iOS 风格暗色 / 亮色两套语义色。
//!
//! 取值与 `docs/design-system/openstark.md` 对应；组件库主题由 `gpui-component`
//! 管理，这里只提供外壳自绘需要的语义色。

use gpui::{Hsla, rgb, rgba};

/// 外壳自绘使用的语义色。
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// 主编辑区背景。
    pub bg: Hsla,
    /// 侧栏、标题栏、状态栏玻璃底（半透明叠在 `bg` 上）。
    pub side_bg: Hsla,
    /// 分组卡片、面板背景。
    pub surface: Hsla,
    /// 次级面板、输入框、分段控件轨道。
    pub surface2: Hsla,
    /// 选中行、激活项、按下态。
    pub surface3: Hsla,
    /// 分隔线、面板边框。
    pub border: Hsla,
    /// 主文字。
    pub fg: Hsla,
    /// 次级文字、行号。
    pub fg2: Hsla,
    /// 弱化文字、占位符。
    pub fg_muted: Hsla,
    /// 强调色（聚焦、激活）。
    pub accent: Hsla,
    /// 强调色作为文字时的取值。
    pub accent_text: Hsla,
    /// 工具栏 / 侧栏选中项的蓝色着色底。
    pub tint: Hsla,
    /// 错误、关闭按钮。
    pub danger: Hsla,
    /// 新增、成功、诊断信息。
    pub success: Hsla,
    /// 警告、已修改、搜索命中。
    pub warn: Hsla,
    /// Diff 新增行背景。
    pub diff_add_bg: Hsla,
    /// Diff 新增行行号区背景。
    pub diff_add_gutter_bg: Hsla,
    /// Diff 删除行背景。
    pub diff_del_bg: Hsla,
    /// Diff 删除行行号区背景。
    pub diff_del_gutter_bg: Hsla,
    /// Diff 修改行背景。
    pub diff_mod_bg: Hsla,
    /// Diff 修改行行号区背景。
    pub diff_mod_gutter_bg: Hsla,
    /// Diff 修改行中间映射区与行内字符差异高亮背景。
    pub diff_mod_inline: Hsla,
    /// 查找命中背景。
    pub find_bg: Hsla,
    /// 编辑器选区。
    pub selection: Hsla,
}

impl Palette {
    /// 黑夜主题（默认）。
    pub fn dark() -> Self {
        Self {
            bg: rgb(0x000000).into(),
            side_bg: rgba(0x1c1c1ec7).into(),
            surface: rgb(0x1c1c1e).into(),
            surface2: rgb(0x2c2c2e).into(),
            surface3: rgb(0x3a3a3c).into(),
            border: rgba(0x5454588c).into(),
            fg: rgb(0xffffff).into(),
            fg2: rgb(0xc7c7cc).into(),
            fg_muted: rgb(0xaeaeb2).into(),
            accent: rgb(0x0a84ff).into(),
            accent_text: rgb(0x64a8ff).into(),
            tint: rgba(0x0a84ff33).into(),
            danger: rgb(0xff8a80).into(),
            success: rgb(0x30d158).into(),
            warn: rgb(0xff9f0a).into(),
            diff_add_bg: rgb(0x24382e).into(),
            diff_add_gutter_bg: rgb(0x294436).into(),
            diff_del_bg: rgb(0x381c1b).into(),
            diff_del_gutter_bg: rgb(0x4a2422).into(),
            diff_mod_bg: rgb(0x222b33).into(),
            diff_mod_gutter_bg: rgb(0x25323e).into(),
            diff_mod_inline: rgb(0x385570).into(),
            find_bg: rgb(0x423803).into(),
            selection: rgb(0x032a52).into(),
        }
    }

    /// 白天主题。
    pub fn light() -> Self {
        Self {
            bg: rgb(0xffffff).into(),
            side_bg: rgba(0xf2f2f7db).into(),
            surface: rgb(0xffffff).into(),
            surface2: rgb(0xf2f2f7).into(),
            surface3: rgb(0xe5e5ea).into(),
            border: rgba(0x3c3c432e).into(),
            fg: rgb(0x000000).into(),
            fg2: rgb(0x3a3a3c).into(),
            fg_muted: rgb(0x636366).into(),
            accent: rgb(0x007aff).into(),
            accent_text: rgb(0x0058b0).into(),
            tint: rgba(0x007aff24).into(),
            danger: rgb(0xc4000f).into(),
            success: rgb(0x167033).into(),
            warn: rgb(0xa35200).into(),
            diff_add_bg: rgb(0xdaf5e1).into(),
            diff_add_gutter_bg: rgb(0xbfe9cb).into(),
            diff_del_bg: rgb(0xffe4e2).into(),
            diff_del_gutter_bg: rgb(0xf7c9c5).into(),
            diff_mod_bg: rgb(0xeaf2fd).into(),
            diff_mod_gutter_bg: rgb(0xdce9fa).into(),
            diff_mod_inline: rgb(0xb9d4f7).into(),
            find_bg: rgb(0xffeb99).into(),
            selection: rgb(0xcce4ff).into(),
        }
    }

    /// 按主题开关取色板。
    pub fn for_dark(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }
}
