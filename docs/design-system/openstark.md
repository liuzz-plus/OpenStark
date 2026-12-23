---
name: OpenStark
---

# OpenStark 设计系统

设计语言基准：iOS 风格的极简编辑器——以亮色为默认主题（白底、iOS 系统材质分组表面、半透明玻璃工具栏与侧栏、克制的系统蓝强调色、iOS 系统色语法高亮、圆角连续曲率观感（近似 squircle 的大圆角）），同时提供深色主题（`data-theme="dark"`）；两套主题共用同一组语义 token，只替换取值。形态是编辑器而非 IDE：界面密集但有呼吸。

## Colors

深色主题（`data-theme="dark"`）：

| Token | Value | Use |
| --- | --- | --- |
| `--bg` | `#000000` | 主编辑区背景（iOS 深色系统背景） |
| `--bg-side` | `rgba(28,28,30,0.78)` | 侧边栏、标题栏、状态栏玻璃底（叠加在 `--bg` 上） |
| `--bg-stage` | `#0b0b0d` | 原型画布背景 |
| `--surface` | `#1c1c1e` | 分组卡片、面板、弹层背景 |
| `--surface-2` | `#2c2c2e` | 卡片内行、次级面板、输入框 |
| `--surface-3` | `#3a3a3c` | 选中行、激活项、按下态 |
| `--select-bg` | `#032a52` | 编辑器选区、列表选中（合成后） |
| `--tint-bg` | `rgba(10,132,255,0.2)` | 工具栏/侧栏选中项的蓝色着色底 |
| `--border` | `rgba(84,84,88,0.55)` | 分隔线、面板边框 |
| `--border-strong` | `rgba(120,120,128,0.7)` | 浮层边框、输入框边框 |
| `--fg` | `#ffffff` | 主文字、代码默认色 |
| `--fg-2` | `#c7c7cc` | 次级文字、行号、面包屑 |
| `--fg-muted` | `#aeaeb2` | 弱化文字、注释、占位符 |
| `--accent` | `#0a84ff` | 唯一强调色：聚焦、激活、填充、滑块 |
| `--accent-fill` | `#0a6ad0` | 实心按钮填充（白字达 AA） |
| `--accent-contrast` | `#ffffff` | 强调色实心背景上的文字色 |
| `--accent-text` | `#64a8ff` | 强调色作为文字时的取值（亮于 `--accent`，全表面达 AA） |
| `--success` | `#30d158` | 新增、成功、诊断信息 |
| `--warn` | `#ff9f0a` | 警告、已修改、搜索命中 |
| `--danger` | `#ff8a80` | 错误、删除、冲突 |
| `--diff-add-bg` | `#08210e` | Diff 新增行背景 |
| `--diff-del-bg` | `#290b09` | Diff 删除行背景 |
| `--find-bg` | `#423803` | 查找命中背景 |
| `--syn-keyword` | `#ff7ab2` | 语法：关键字（粉） |
| `--syn-string` | `#ff8f6b` | 语法：字符串（橙红） |
| `--syn-number` | `#ffd60a` | 语法：数字（黄） |
| `--syn-type` | `#64d2ff` | 语法：类型、注解（青） |
| `--syn-func` | `#6aa6ff` | 语法：函数、方法（蓝） |
| `--syn-prop` | `#d88bff` | 语法：属性、键名（紫） |
| `--syn-tag` | `#ff9f0a` | 语法：标签、HTML 元素（橙） |
| `--syn-punct` | `#aeaeb2` | 语法：标点、运算符（灰） |

亮色主题（默认，`:root` 取值）：

| Token | Value | Use |
| --- | --- | --- |
| `--bg` | `#ffffff` | 主编辑区背景 |
| `--bg-side` | `rgba(242,242,247,0.86)` | 侧边栏、标题栏、状态栏玻璃底 |
| `--bg-stage` | `#e5e5ea` | 原型画布背景 |
| `--surface` | `#ffffff` | 分组卡片、面板、弹层背景 |
| `--surface-2` | `#f2f2f7` | 卡片内行、次级面板、输入框 |
| `--surface-3` | `#e5e5ea` | 选中行、激活项、按下态 |
| `--select-bg` | `#cce4ff` | 编辑器选区、列表选中 |
| `--tint-bg` | `rgba(0,122,255,0.14)` | 选中项蓝色着色底 |
| `--border` | `rgba(60,60,67,0.18)` | 分隔线、面板边框 |
| `--border-strong` | `rgba(60,60,67,0.32)` | 浮层边框、输入框边框 |
| `--fg` | `#000000` | 主文字、代码默认色 |
| `--fg-2` | `#3a3a3c` | 次级文字、行号、面包屑 |
| `--fg-muted` | `#636366` | 弱化文字、注释、占位符 |
| `--accent` | `#007aff` | 唯一强调色 |
| `--accent-fill` | `#0062cc` | 实心按钮填充 |
| `--accent-contrast` | `#ffffff` | 强调色实心背景上的文字色 |
| `--accent-text` | `#0058b0` | 强调色作为文字时的取值 |
| `--success` | `#167033` | 新增、成功 |
| `--warn` | `#a35200` | 警告、搜索命中 |
| `--danger` | `#c4000f` | 错误、删除 |
| `--diff-add-bg` | `#daf5e1` | Diff 新增行背景 |
| `--diff-del-bg` | `#ffe4e2` | Diff 删除行背景 |
| `--find-bg` | `#ffeb99` | 查找命中背景 |
| `--syn-keyword` | `#ad3da4` | 语法：关键字 |
| `--syn-string` | `#c41a16` | 语法：字符串 |
| `--syn-number` | `#0b4f9e` | 语法：数字 |
| `--syn-type` | `#0b6a8a` | 语法：类型、注解 |
| `--syn-func` | `#2b5fb0` | 语法：函数、方法 |
| `--syn-prop` | `#8944ab` | 语法：属性、键名 |
| `--syn-tag` | `#a34a00` | 语法：标签、HTML 元素 |
| `--syn-punct` | `#3c3c43` | 语法：标点、运算符 |

通用（两套主题共用）：

| Token | Value | Use |
| --- | --- | --- |
| `--shadow-win-color` | `rgba(0,0,0,0.55)` | 应用窗口投影色（亮色取 `--light-shadow-win-color`） |
| `--shadow-float-color` | `rgba(0,0,0,0.6)` | 命令面板/对话框投影色（亮色取 `--light-shadow-float-color`） |
| `--shadow-win` | `0 24px 80px var(--shadow-win-color)` | 应用窗口投影 |
| `--shadow-float` | `0 24px 80px var(--shadow-float-color)` | 浮层投影 |
| `--overlay-bg` | `rgba(0,0,0,0.5)` | 模态遮罩 |
| `--glass-blur` | `24px` | 标题栏/状态栏/浮层的背景模糊半径 |
| `--light-shadow-win-color` | `rgba(0,0,0,0.18)` | 亮色窗口投影色 |
| `--light-shadow-float-color` | `rgba(0,0,0,0.22)` | 亮色浮层投影色 |
| `--light-overlay-bg` | `rgba(0,0,0,0.25)` | 亮色模态遮罩 |
| `--preview-bg` | `#fbfaf7` | HTML 预览页背景（模拟独立网页） |
| `--preview-surface` | `#ffffff` | HTML 预览页卡片面 |
| `--preview-fg` | `#1f2127` | HTML 预览页主文字 |
| `--preview-fg-2` | `#4c5160` | HTML 预览页次级文字 |
| `--preview-border` | `#dedbd2` | HTML 预览页边框 |
| `--preview-accent` | `#2f5f9e` | HTML 预览页示例按钮 |
| `--preview-accent-fg` | `#ffffff` | HTML 预览页示例按钮文字 |
| `--tree-indent` | `12px` | 资源管理器层级缩进（可在设置中调整 8–28px） |
| `--tree-row-h` | `24px` | 资源管理器行高（可在设置中调整 20–36px） |
| `--sidebar-w` | `248px` | 侧栏宽度（可拖动右边缘在 180–460px 间调整） |

## Fonts

| Token | Value | Use |
| --- | --- | --- |
| `--font-ui` | `-apple-system, "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", "PingFang SC", system-ui, sans-serif` | 界面文字 |
| `--font-mono` | `"Cascadia Code", "Cascadia Mono", "JetBrains Mono", Consolas, "Microsoft YaHei Mono", monospace` | 代码、终端、行号、键帽 |
| `--font-math` | `"Cambria Math", "STIX Two Math", serif` | Markdown 公式（KaTeX） |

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
| `--r-sm` | `4px` | 标签、徽标、键帽 |
| `--r-md` | `8px` | 按钮、输入框、列表项、分段控件段 |
| `--r-lg` | `12px` | 卡片、面板、浮层 |
| `--r-xl` | `18px` | 对话框、命令面板、分组卡片（iOS 大圆角） |

## Usage

- 唯一强调色 `--accent` 每屏可见使用不超过 2 处（一个激活态 + 一个主操作）；选中项用 `--tint-bg` 着色底 + `--accent` 图标/文字；链接与 wikilink 用 `--accent-text`。
- 层级用表面（`--bg` → `--surface` → `--surface-2` → `--surface-3`）与 1px 半透明 `--border` 表达；标题栏、状态栏、侧栏、浮层使用半透明玻璃底（`backdrop-filter: blur(var(--glass-blur))`）。
- 圆角是 iOS 观感的关键：按钮/输入/列表项 8px，卡片与面板 12px，对话框、命令面板与设置分组 18px。
- 分段控件（segmented control）：外层轨道 `--surface-2`（8px 圆角），选中段 `--surface-3`（深色）/`--bg`（亮色）+ 小投影；用于标签栏切换、Git 子视图、预览工具栏。
- 控件以 iOS 系统控件为蓝本：开关用 51×31 胶囊（选中 `--accent` 填充，白圆 knob），复选框 18px 圆角，分段控件作标签/模式切换，列表行用分组卡片 + 内缩分隔线。
- 代码与数值一律 `--font-mono`；界面标签、按钮、菜单、面板标题用 `--font-ui`（`-apple-system` 优先）。
- 小字号（12–13px）使用正字距 `0.01em–0.02em`；大标题用 `-0.01em`。
- 表格/列表数值列右对齐并开启 `tabular-nums`。
- 动效只用于状态确认与浮层进出：悬停/按下 100ms，浮层进入 180ms，`cubic-bezier(0.2, 0, 0, 1)`；浮层与侧栏展开用 `transform: scale/translate` 过渡；`prefers-reduced-motion: reduce` 时移除位移与缩放，只保留颜色/透明度变化。
- 图标为 1.8px 描边、`currentColor`、端点圆角（`stroke-linecap: round`）的 SVG 线性图标（SF Symbols 观感），不用 emoji。
- 语义色仅用于其语义场景（diff、诊断、成功/失败反馈），不做装饰；每个语义色配对应色相低对比背景 token。
- 原型中所有界面数据均为演示数据，用 `演示项目` 标识，不得当作真实产品事实。
