# 变更日志

格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本遵循 SemVer。发布时按 [Git 工作流程](docs/Git工作流程.md) 更新本文件。

## [1.5.0] - 2026-12-24

### Added

- 资源管理器：定位当前打开文件按钮（自动展开父目录链、选中并滚动到对应行）
- 资源管理器：常显滚动条，悬停时加粗加宽，便于长列表操作
- 资源管理器：补全文件类型图标（代码、脚本、配置、文档、图片、音视频、压缩包、数据库、字体、二进制、密钥、补丁等）
- 资源管理器与左侧工具栏的操作图标均带中文悬停提示
- 设置页二级分类：外观/编辑器/更新与最近项目在分类下提供子分类导航，设置分组按子分类切换显示
- 安装器可发现性注册：`App Paths\OpenStark.exe`（Win+R 直接启动）、ARP 安装位置与图标、`Applications\OpenStark.exe` 与 `.md/.txt/.html/.htm/.json` 关联（注册到“打开方式”候选，不抢占默认程序）

### Changed

- 标签栏移除「新建标签」+ 按钮
- 临时标签双击即固定为正式标签；标签关闭按钮双击不再误关闭
- 文件夹与工具栏项的悬停底色改用更明显的表面色，避免亮色主题下不可见
- 空目录链合并改为逐层展开：收起只显示首层目录名，展开一层才合并下一层
- 资源管理器树行固定高度与固定容器结构，消除展开长目录时的高度抖动
- 设置页左栏背景铺满整列，修复高度不足时背景上下割裂
- 输入框、右键菜单、对话框、通知与菜单弹层打开时隐藏 WebView2 预览，弹层不再被网页覆盖
- 浏览器标签地址栏改为可直接编辑输入（按 Enter 导航），标签标题同步更新

## [1.4.2] - 2026-12-24

### Fixed

- 设置页「更新与最近项目」点击「打开发布页」「下载安装包」不再闪退：外部链接改由 gpui 的异步 `open_url` 打开，避免在事件分发内同步调用 `ShellExecuteW` 造成重入崩溃

## [1.4.1] - 2026-12-23

### Added

- 资源管理器仿 VS Code 交互：单击文件夹展开/收起并选中、单击文件打开临时标签（标题斜体）、双击固定为正式标签、顶部新建文件/文件夹按当前选中文件夹层级创建
- 资源管理器与标签页右键菜单：新建文件/新建文件夹/打开预览/重命名/删除；关闭/关闭其他/关闭右侧/全部关闭/固定标签页
- 资源管理器空目录链合并显示（唯一子目录且无文件时合并为 `a/b/c` 单行）
- 资源管理器悬停显示完整名称提示；移除行内重命名/删除按钮
- 资源管理器缩进（8–28px，默认 12px）与行高（20–36px，默认 24px）可在设置页调整
- 侧栏右边缘可拖动调宽（180–460px），松开后写入 `settings.toml` 的 `appearance.sidebarWidth`
- 无标签时默认显示欢迎页（打开文件夹 / 快速打开 / 最近项目），欢迎页不作为标签页
- Markdown 编辑/预览页右上角浮动模式选择器（源码 / 预览 / 分屏），移除 Markdown 文件的眼睛按钮
- Markdown 预览点击 http/https 链接在新标签页的浏览器视图打开，含后退/前进/刷新、可编辑地址栏与开发人员工具

### Changed

- 通知弹层与浮动通知层级高于 WebView2 预览，打开通知/菜单弹层时临时隐藏预览，点击内容区关闭通知弹层
- 标签关闭按钮保留悬停显隐与占位；关闭最后一个标签后显示欢迎页

## [1.3.0] - 2026-12-23

### Added

- 应用图标：`assets/icons/app.ico` 嵌入 exe、MSI 与快捷方式，安装向导使用品牌横幅与对话框位图
- 安装向导：自定义安装位置对话框，浏览选择文件夹后自动追加 `OpenStark` 子文件夹；桌面与开始菜单快捷方式（可取消勾选）
- 通知中心：左下角通知图标（未读徽标）与历史弹层，支持单条删除与清空全部
- 设置页 IDEA 风格分类导航与独立设置分组：语言服务器路径输入、终端 Shell 输入、编辑器开关、更新说明与发布页/安装包链接
- 更新检查解析 GitHub Release 产物地址、发布时间与完整更新说明

### Changed

- 标签栏标签左对齐；关闭按钮仅在悬停标签时显示并预留独立区域，避免误触与宽度跳动
- 专注模式应用图标与工具栏图标同尺寸对齐
- 左侧工具栏收窄至 52px，图标放大至 24px，按钮 32×32，间距更疏
- 浮动通知移至右上角，3.2 秒自动关闭，支持点击或关闭按钮手动关闭，并写入通知历史
- 可交互原型与官网原型副本同步上述界面变更
- 默认主题改为亮色（应用、官网与可交互原型）；应用内 logo 改为随主题切换的星芒图标（亮色玻璃底 / 暗色玻璃底两版）

## [1.2.1] - 2026-12-23

### Fixed

- 安装布局数据目录统一：`<安装>/bin/OpenStark.exe` 的数据写入 `<安装>/data/`，不再在 `bin/data/` 下创建目录
- `build.rs` 在 git HEAD 或引用变化后重新计算构建哈希

## [1.2.0] - 2026-12-23

### Added

- 项目文档、技术栈选型、产品定义与开发规范
- Git 工作流程与变更日志
- Cargo workspace 与基础 crate 骨架（app、ui、editor-core、lsp、terminal、git、search、preview、agent）
- gpui 0.3 + gpui-component 1.1 窗口外壳：沉浸式无标题栏、左侧工具栏、侧栏、标签栏、状态栏
- WiX 6 MSI 安装包骨架：bin/data 分离、MajorUpgrade、卸载时提示备份并询问是否删除 data
- 开发环境文档与 MSI 构建脚本
- 编辑器大文件虚拟化视图与 IME 组合输入测试（openstark-ui/editor）
- WebView2 嵌入宿主与预览视图：显式用户数据目录、bounds/DPI 同步、焦点转发、标签切换显隐（openstark-preview/webview2、openstark-ui/preview）
- 终端 PTY 会话、alacritty_terminal 网格解析与 gpui 自绘视图（openstark-terminal、openstark-ui/terminal）
- 阶段 0 手动验证窗口 `cargo run -p openstark-app --example phase0_verify`
- 编辑核心：TextBuffer 坐标/UTF-16 换算、撤销重做与语言识别（openstark-editor-core）
- 搜索：glob 与目录过滤、可取消、正则/全词替换（openstark-search）
- Git：暂存/提交/分支/合并/日志/文件 Diff/Stash/回滚（openstark-git）
- LSP：JSON-RPC 帧传输、stdio 客户端、五种语言服务器探测与编辑器 provider 接入（openstark-lsp、openstark-ui/lsp_bridge）
- 预览：Markdown（GFM + 内置 KaTeX/Mermaid 资源 + wikilink）、HTML、图片预览与 WebView2 虚拟主机映射（openstark-preview、openstark-ui/preview）
- 应用外壳：文件树与新建/重命名/删除、多标签与未保存确认、搜索面板、Git 面板与提交窗口、终端标签页、命令面板、快速打开、设置页（TOML schemaVersion）、亮/暗主题跟随系统、专注模式（openstark-ui）
- 终端视图：键盘输入、滚轮回滚、选择复制、按视口自适应行列
- 语言高亮：启用 tree-sitter 语法包（Java/TypeScript/JavaScript/HTML/CSS/Markdown/YAML/TOML）并注册 XML
- LSP 查找引用、格式化文档与重命名符号（Shift+F12 / Ctrl+Alt+L / Shift+F6）
- 终端多会话列表与可拖拽调整宽度；Git 提交窗口逐项勾选、提交按钮禁用态与并排 Diff
- Git 侧栏全选/勾选、分支合并、拉取/推送/获取（回退 git 命令行）
- 预览页与编辑器双向滚动同步；WebView2 不可用时回退系统 Edge/Chrome `--app` 窗口再降级 gpui 原生渲染
- 设置页快捷键改键并即时生效（持久化到 settings.toml）
- 远端工作区：`openstark-agent`（Linux musl 静态链接、逐行 JSON stdio 协议、`--version` 版本校验）、WSL 优先经 `/mnt` 路径运行本地 agent 并回退上传、SSH 经 gzip+base64 上传并校验 sha256、连接配置保存到 `data/config/remote.toml`
- 远端转发：文件树与读写（新建/重命名/删除）、搜索、LSP（initialize 握手、补全/悬停/定义/代码操作/诊断）、PTY 终端、Git（状态/分支/日志/Diff/暂存/提交/回退/Stash/合并/cli）
- 远端面板：连接按分组展示、折叠、新建/编辑连接对话框、状态栏远端标识（`SSH host · 项目` / `WSL distro · 项目`）、快速打开远端文件、远端终端
- 知识库：`data/knowledge/` 多知识库笔记浏览、新建/重命名/删除、双链 `[[页面]]` 与反向链接、`#标签` 筛选、全文搜索、Markdown 预览与双链点击跳转/一键创建、备份知识库入口与设置页备份记录
- 编辑增强：左右分屏（Ctrl+Alt+S / 命令面板）、大纲符号面板（Java/TypeScript/Markdown/JSON/YAML/TOML/CSS/HTML/XML）、标签拖拽重排
- 任务运行器：按 pom.xml / build.gradle / package.json 发现 Maven / Gradle / npm 任务，支持工作区 `tasks.toml` 自定义任务，任务在 PTY 终端中执行
- Git 增强：分支浮层变基与交互式 rebase 待办编辑（pick/reword/drop/squash/fixup）、提交日志 cherry-pick、逐行 Blame 侧栏（Ctrl+Alt+B）、提交历史搜索
- 外壳增强：最近项目列表（欢迎页 / 设置页）、会话恢复（工作区与打开文件写入 `data/state/session.toml`）、内置升级检查（GitHub Releases API + 24 小时缓存 + 设置页与命令面板入口）
- 远端连接支持 SSH 私钥文件路径（`identity`）与首次连接自动接受主机密钥
- 远端搜索改为 agent 后台线程执行并支持 `search_cancel` 取消；新增 `search_replace` 批量替换与 `fs_watch`/`fs_unwatch` 目录监听（`fs_changed` 事件触发文件树与 Git 状态防抖刷新）
- 知识库笔记增加编辑入口，在编辑器标签中打开 Markdown 笔记
- 预览工具栏：Markdown 预览锁定与同步滚动、图片预览缩放（25%–400%）、HTML 预览查看源码/返回预览
- 升级回滚快照：启动时把当前版本 `bin/` 快照到 `data/rollback/<版本>+<构建哈希>/`，保留当前版本与上一版
- 分屏右栏支持选择文件切换；大纲面板支持分屏编辑器
- 大文件降级：文本超过 8MB 或行数达到 20 万行时以纯文本模式打开并提示
- 编辑器启用内置查找替换面板（Ctrl+F 查找、Ctrl+H 替换）
- 搜索面板支持包含/排除 glob 过滤（本地与远端）
- Git 侧栏本地更改按文件夹树形分组（文件夹可折叠），新增本地更改 / 历史分段；分支浮层按本地分支 / 远程分支 / 标签分组
- Git 提交窗口支持修改上次提交（amend）、忽略空白 Diff 开关与提交并推送；提交信息输入 `@` 触发路径/类名补全候选
- 图片预览工具栏显示图片尺寸与格式元信息
- 问题面板：汇总本地与远端 LSP 诊断并支持点击跳转，状态栏诊断计数与编辑器底部诊断条可打开问题面板
- 编辑器括号匹配高亮（光标位于括号上或紧邻括号时高亮配对括号）
- 设置页改为左侧分类（外观 / 编辑器 / 语言服务器 / 终端 / 知识库 / 更新与最近项目 / 快捷键）
- 性能基准：`scripts/bench.ps1`（冷启动、空载内存、100MB 日志搜索）、`search_bench` 示例与编辑器首屏/输入延迟测试
- 远端 LSP 实机测试（`ssh_lsp`）与 SSH 端到端测试（`ssh_connect`）

### Fixed

- 远端 LSP 的 `initialize` 使用远端 POSIX 路径直接编码 URI（避免 Windows 上把 `/tmp/...` 当作相对路径拼上本机目录），`processId` 传 `null` 避免远端语言服务器检测不到本机进程后自行退出
- 远端 LSP 初始化失败时清除客户端状态并提示，不再把失败状态标记为就绪
- 终端输入空格键丢失
- 搜索命中上限 10000 条并在命中回调内检查取消标记与上限，避免超大文件搜索占用过多内存
- 修复升级检查、提交窗口与终端视口在实机验证中暴露的问题
