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
