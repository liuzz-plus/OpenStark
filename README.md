# OpenStark

个人自用的 Windows 桌面代码编辑器：核心能力内置、不做扩展机制，启动快、内存低、大文件流畅，覆盖 Java 全栈日常开发。

## 文档

- [产品定义](docs/产品定义.md) — 目标、功能范围、性能指标、知识库定义
- [技术栈选型](docs/技术栈选型.md) — 技术栈决策、选型依据、性能关键点
- [视觉设计](docs/视觉设计.md) — 色彩、字体、布局、组件规格与动效
- [交互设计](docs/交互设计.md) — 窗口骨架、视图切换、快捷键、关键流程
- [可交互原型](原型/OpenStark-可交互原型.html) — 暗色/亮色、六个界面场景可点击切换
- [开发环境](docs/开发环境.md) — 工具链、首次初始化、常用命令、数据目录约定
- [Git 工作流程](docs/Git工作流程.md) — 分支模型、提交规范、标签与 Release 流程
- [开发流程](WORKFLOW.md) — 编码、测试、发布约定
- [任务清单](TODO.md) — 分阶段里程碑与待办
- [变更日志](CHANGELOG.md) — 版本变更记录
- [AI 协作规则](AGENTS.md) — 使用 AI 编码代理时的项目约束

## 当前状态

阶段 0 完成：Cargo workspace 与九个基础 crate 骨架、gpui 0.3 + gpui-component 1.1 窗口外壳、WiX 6 MSI 骨架，以及大文件虚拟化滚动与 IME 输入、WebView2 嵌入 gpui 窗口、终端（ConPTY + alacritty_terminal）gpui 自绘三项关键验证均已落地。下一步：阶段 1 本地完整闭环。

## 目标速览

- 仅 Windows 桌面，WiX MSI 安装版，默认安装到 `%LOCALAPPDATA%\OpenStark`
- 安装目录 `bin/` 与 `data/` 分离，配置与临时数据只写安装目录内
- Rust + gpui + gpui-component；LSP、tree-sitter、内置终端、IDEA 风格 Git、SSH/WSL 远端、标签页预览、Obsidian 式知识库
- 不做扩展机制、调试器、AI 助手、主题市场

## 性能目标

- 冷启动到可编辑 < 300ms；空载内存 < 100MB
- 10 万行文件 < 200ms 首屏，滚动稳 60fps
- 输入延迟 < 16ms 帧预算
