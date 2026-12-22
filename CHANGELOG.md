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
