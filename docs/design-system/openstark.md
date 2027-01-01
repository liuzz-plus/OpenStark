---
name: OpenStark
---

# OpenStark 设计系统

设计语言基准：极简浅色——统一近白画布、白色面板与 1px 边框区分区域、单一可配置强调色（默认克莱因蓝 `#002FA7`）；同时提供深色主题（`data-theme="dark"`）；两套主题共用同一组语义 token，只替换取值。形态是编辑器而非 IDE：界面密集但有呼吸。取值与 `原型/v2/styles/tokens.css` 一致。

## Colors

亮色主题（默认，`:root` 取值）：

| Token | Value | Use |
| --- | --- | --- |
| `--bg` | `#ffffff` | 全局统一浅色底 |
| `--bg-subtle` | `#ffffff` | 画布与面板同色，靠边框区分 |
| `--bg-panel` | `#ffffff` | 面板背景 |
| `--bg-raised` | `#ffffff` | 浮层、弹层、卡片背景 |
| `--bg-inset` | `#eef1f6` | 内嵌区域：代码块、分段轨道、表格头、填充输入 |
| `--bg-hover` | `#f4f6fc` | 悬停底色 |
| `--bg-active` | `#e8eefc` | 激活底色 |
| `--border` | `#e1e7f3` | 分隔线、面板边框 |
| `--border-strong` | `#c5d0e4` | 浮层边框、输入框边框 |
| `--fg` | `#141a24` | 主文字、代码默认色 |
| `--fg-2` | `#465061` | 次级文字、行号、面包屑 |
| `--fg-muted` | `#7a879c` | 弱化文字、注释、占位符 |
| `--fg-inverse` | `#ffffff` | 强调色实心背景上的文字色 |
| `--accent` | `#002FA7` | 强调色种子：聚焦、激活、填充、滑块 |
| `--accent-hover` | `color-mix(in oklab, var(--accent) 86%, #000)` | 主按钮悬停填充 |
| `--accent-text` | `color-mix(in oklab, var(--accent) 88%, #000)` | 强调色作为文字时的取值 |
| `--accent-soft` | `color-mix(in oklab, var(--accent) 10%, var(--bg))` | 标签选中、列表选中行 |
| `--accent-soft-strong` | `color-mix(in oklab, var(--accent) 16%, var(--bg))` | 工具栏 / 侧栏 / 图标按钮选中项着色底 |
| `--success` | `#1a7f37` | 新增、成功、诊断信息 |
| `--warn` | `#9a5b00` | 警告、已修改、搜索命中 |
| `--danger` | `#c22b2b` | 错误、删除、冲突 |
| `--row-selected` | `#eef0f4` | 树行 / 列表行选中底色 |
| `--git-modified` | `#1a7f37` | Git：已修改（M） |
| `--git-added` | `#15803d` | Git：已跟踪新增（A） |
| `--git-untracked` | `#c22b2b` | Git：未跟踪（U） |
| `--git-deleted` | `#7a879c` | Git：删除（D） |
| `--git-conflict` | `#c22b2b` | Git：冲突（!） |
| `--git-ignored` | `#9a6700` | Git：忽略（黄） |
| `--syn-keyword` | `#9a2c8f` | 语法：关键字 |
| `--syn-string` | `#a63a14` | 语法：字符串 |
| `--syn-number` | `#1155a3` | 语法：数字 |
| `--syn-type` | `#0b6a7c` | 语法：类型、注解 |
| `--syn-func` | `#1f4fa8` | 语法：函数、方法 |
| `--syn-prop` | `#6d3a9e` | 语法：属性、键名 |
| `--syn-tag` | `#93430a` | 语法：标签、HTML 元素 |
| `--syn-punct` | `#5b626d` | 语法：标点、运算符 |
| `--syn-comment` | `#7a818c` | 语法：注释 |
| `--diff-add-bg` | `#dff3e4` | Diff 新增行背景 |
| `--diff-add-gutter` | `#c4e6cd` | Diff 新增行行号区背景 |
| `--diff-del-bg` | `#fbdfdd` | Diff 删除行背景 |
| `--diff-del-gutter` | `#f0c2be` | Diff 删除行行号区背景 |
| `--diff-mod-bg` | `color-mix(in oklab, var(--accent) 7%, var(--bg))` | Diff 修改行背景 |
| `--diff-mod-gutter` | `color-mix(in oklab, var(--accent) 14%, var(--bg))` | Diff 修改行行号区背景 |
| `--find-bg` | `#ffe9a3` | 查找命中背景 |
| `--select-bg` | `color-mix(in oklab, var(--accent) 24%, var(--bg))` | 编辑器选区、列表选中 |

深色主题（`data-theme="dark"`）：

| Token | Value | Use |
| --- | --- | --- |
| `--bg` | `#1c1e24` | 全局统一底色 |
| `--bg-subtle` | `#1c1e24` | 画布层 |
| `--bg-panel` | `#1c1e24` | 面板背景 |
| `--bg-raised` | `#23262d` | 浮层、弹层、卡片背景 |
| `--bg-inset` | `#17191e` | 内嵌区域 |
| `--bg-hover` | `#262a33` | 悬停底色 |
| `--bg-active` | `#303643` | 激活底色 |
| `--border` | `#2e323c` | 分隔线、面板边框 |
| `--border-strong` | `#4a5160` | 浮层边框、输入框边框 |
| `--fg` | `#eceef3` | 主文字、代码默认色 |
| `--fg-2` | `#bdc4d2` | 次级文字、行号、面包屑 |
| `--fg-muted` | `#7e8797` | 弱化文字、注释、占位符 |
| `--fg-inverse` | `#14161a` | 强调色实心背景上的文字色 |
| `--accent` | `#002FA7` | 强调色种子（亮/暗共用） |
| `--accent-hover` | `color-mix(in oklab, var(--accent) 82%, #fff)` | 主按钮悬停填充 |
| `--accent-text` | `color-mix(in oklab, var(--accent) 62%, #fff)` | 强调色作为文字时的取值 |
| `--accent-soft` | `color-mix(in oklab, var(--accent) 24%, var(--bg))` | 标签选中、列表选中行 |
| `--accent-soft-strong` | `color-mix(in oklab, var(--accent) 34%, var(--bg))` | 工具栏 / 侧栏 / 图标按钮选中项着色底 |
| `--success` | `#5cc27a` | 新增、成功、诊断信息 |
| `--warn` | `#e0a24a` | 警告、已修改、搜索命中 |
| `--danger` | `#f07a76` | 错误、删除、冲突 |
| `--row-selected` | `#2a3140` | 树行 / 列表行选中底色 |
| `--git-modified` | `#5cc27a` | Git：已修改（M） |
| `--git-added` | `#6bd08a` | Git：已跟踪新增（A） |
| `--git-untracked` | `#f07a76` | Git：未跟踪（U） |
| `--git-deleted` | `#9aa3b2` | Git：删除（D） |
| `--git-conflict` | `#f07a76` | Git：冲突（!） |
| `--git-ignored` | `#e0b04a` | Git：忽略（黄） |
| `--syn-keyword` | `#d98fd6` | 语法：关键字 |
| `--syn-string` | `#f2a277` | 语法：字符串 |
| `--syn-number` | `#7fb0f2` | 语法：数字 |
| `--syn-type` | `#63c5d6` | 语法：类型、注解 |
| `--syn-func` | `#86b4f5` | 语法：函数、方法 |
| `--syn-prop` | `#c39ae6` | 语法：属性、键名 |
| `--syn-tag` | `#e5a76d` | 语法：标签、HTML 元素 |
| `--syn-punct` | `#9aa2af` | 语法：标点、运算符 |
| `--syn-comment` | `#79818f` | 语法：注释 |
| `--diff-add-bg` | `#1f3527` | Diff 新增行背景 |
| `--diff-add-gutter` | `#294634` | Diff 新增行行号区背景 |
| `--diff-del-bg` | `#3a2222` | Diff 删除行背景 |
| `--diff-del-gutter` | `#4e2d2d` | Diff 删除行行号区背景 |
| `--diff-mod-bg` | `color-mix(in oklab, var(--accent) 14%, var(--bg))` | Diff 修改行背景 |
| `--diff-mod-gutter` | `color-mix(in oklab, var(--accent) 24%, var(--bg))` | Diff 修改行行号区背景 |
| `--find-bg` | `#4d4215` | 查找命中背景 |
| `--select-bg` | `color-mix(in oklab, var(--accent) 36%, var(--bg))` | 编辑器选区、列表选中 |

语义色浅底（由种子色与 `--bg` 混合）：`--success-soft` / `--warn-soft` / `--danger-soft` 分别为 13% / 14% / 12%（亮色）与 16% / 16% / 16%（暗色）。

文件夹图标色：普通 `--folder-fill` `#eef0f4` / `--folder-stroke` `#b8bfca`（暗色 `#343b49` / `#647086`）；源码根 `#eef3fb` / `#6f9be6`（暗色 `#263449`）；测试根 `#eef6ef` / `#67ad79`（暗色 `#24382c`）；排除目录 `#fbf6e3` / `#d4a72c`（暗色 `#3a3220`）。

文件类型图标：`assets/icons/file-types/<name>.svg`（PKief/vscode-material-icon-theme，MIT，15px 彩色），`file-types/` 资源前缀由 `OpenStarkAssets` 提供；Java 文件使用 IDEA 风格红色 J 图标（`java-idea.svg`）。目录类型按路径判定（`src/main/java` 及其下为源码根，`src/test/java` / `test` / `tests` 及其下为测试根，`target` / `node_modules` / `dist` / `build` / `.idea` / `data` 等为排除目录，`.github` 为 GitHub 目录，其余按名称或 `normal`），展开/收起只改变箭头方向，不使用 folder-open / folder-closed 两种图标。

通用：

| Token | Value | Use |
| --- | --- | --- |
| `--scroll-thumb` | `rgba(100,116,139,0.34)`（暗色 `rgba(148,163,184,0.32)`） | 滚动条滑块 |
| `--scroll-thumb-hover` | `rgba(100,116,139,0.55)`（暗色 `rgba(148,163,184,0.5)`） | 滚动条滑块悬停 |
| `--shadow-float` | `0 16px 44px rgba(28,38,62,0.16), 0 2px 6px rgba(28,38,62,0.06)` | 浮层投影 |
| `--shadow-card` | `0 1px 3px rgba(28,38,62,0.06), 0 4px 14px rgba(28,38,62,0.04)` | 卡片投影 |
| `--shadow-sm` | `0 1px 2px rgba(28,38,62,0.08)` | 控件轻投影 |
| `--overlay-bg` | `rgba(20,26,36,0.32)`（暗色 `rgba(0,0,0,0.55)`） | 模态遮罩 |
| `--tree-row-h` | `22px`（资源管理器与 Git 更改列表树行） | 树行高度基准 |
| `--list-row-h` | `30px` | 列表行高度基准 |
| `--rail-w` | `52px` | 左侧应用工具栏宽度 |
| `--tabbar-h` | `36px`（含标签栏顶栏 40px，另 4px 留白） | 标签栏高度 |
| `--status-h` | `24px` | 状态栏高度 |
| `--subbar-h` | `32px` | 副栏高度 |
| `--sidebar-w` | `240px`（可拖动 180–460px） | 侧栏宽度 |

## Fonts

| Token | Value | Use |
| --- | --- | --- |
| `--font-ui` | `"Noto Sans SC", "PingFang SC", "SF Pro Text", "HarmonyOS Sans SC", "Segoe UI Variable Text", "Microsoft YaHei UI", system-ui, sans-serif` | 界面文字 |
| `--font-mono` | `"JetBrains Mono", "Cascadia Code", "Cascadia Mono", Consolas, "Microsoft YaHei Mono", monospace` | 代码、终端、行号、键帽 |
| `--font-symbol` | `"JetBrains Mono", "Cascadia Code", Consolas, monospace` | 符号、图标字形 |
| `--font-math` | `"Cambria Math", "STIX Two Math", serif` | Markdown 公式（KaTeX） |

字号三档：`--ui-font` 13px / `--ui-font-sm` 12px / `--ui-font-xs` 11px；代码区 `--code-font` 13px / `--code-gutter-font` 12px；代码行高 21px（1.6154×）。

## Spacing

| Token | Value | Use |
| --- | --- | --- |
| `--sp-1` | `2px` | 图标与文字、微距 |
| `--sp-2` | `4px` | 紧凑控件内边距 |
| `--sp-3` | `8px` | 行内边距、列表项间距 |
| `--sp-4` | `12px` | 面板内边距 |
| `--sp-5` | `16px` | 区块间距 |
| `--sp-6` | `20px` | 大区块间距 |
| `--sp-7` | `24px` | 对话框内边距 |
| `--sp-8` | `32px` | 空状态留白 |

## Radii

| Token | Value | Use |
| --- | --- | --- |
| `--r-sm` | `3px` | 小徽标、状态栏按钮、微距控件 |
| `--r-md` | `5px` | 按钮、输入框、标签、行条目 |
| `--r-lg` | `7px` | 卡片、面板、菜单浮层 |
| `--r-xl` | `9px` | 对话框、命令面板、大浮层 |

## Usage

- 唯一强调色 `--accent`（克莱因蓝 `#002FA7`）每屏可见使用不超过 2 处（一个激活态 + 一个主操作）；选中态用 `--accent-soft-strong` 着色底 + `--accent-text` 图标/文字；标签与列表选中行用 `--accent-soft` + `--accent-text`；树行与列表行选中用 `--row-selected` 底色；链接与 wikilink 用 `--accent-text`。
- 层级用表面（`--bg` → `--bg-raised` → `--bg-inset` → `--bg-hover` → `--bg-active`）与 1px `--border` 表达；亮色下画布、侧栏与主区同为白色，靠 1px 边框区分，无玻璃模糊与大投影；浮层用 `--bg-raised` + `--shadow-float`。
- 树行悬停 `--bg-hover`，选中 `--row-selected`（文字保持 `--fg`）；列表项与标签选中 `--accent-soft` + `--accent-text`。
- 圆角四档：3px 徽标与微距控件 / 5px 按钮、输入框、标签、行条目 / 7px 卡片、面板与浮层 / 9px 对话框与命令面板。
- 控件语言：按钮与分段控件为圆角矩形（`--r-md`），输入框/下拉为圆角填充或轻描边；卡片与浮层统一 `--r-lg` / `--r-xl` 圆角。
- 滚动条：全应用统一 8px 细滚动条、透明轨道、圆角滑块，隐藏上下箭头。
- 代码与数值一律 `--font-mono`；界面标签、按钮、菜单、面板标题用 `--font-ui`（Noto Sans SC 优先）。
- 动效只用于状态确认与浮层进出：悬停/按下 `--t-fast` 90ms，浮层进入 `--t-base` 150ms，`cubic-bezier(0.2, 0, 0, 1)`。
- 语义色仅用于其语义场景（diff、诊断、成功/失败反馈），不做装饰；Git 文件状态使用 `--git-*`，不直接复用 `--warn` / `--accent-text`。
- 原型中所有界面数据均为演示数据，不得当作真实产品事实。
