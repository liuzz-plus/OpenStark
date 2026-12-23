# 变更日志

格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本遵循 SemVer。发布时按 [Git 工作流程](docs/Git工作流程.md) 更新本文件。

## [Unreleased]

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
