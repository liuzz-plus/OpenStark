# OpenStark

个人自用的 Windows 桌面代码编辑器：核心能力内置、不做扩展机制，启动快、内存低、大文件流畅，覆盖 Java 全栈日常开发。

## 文档

- [产品定义](docs/产品定义.md) — 目标、功能范围、性能指标、知识库定义
- [技术栈选型](docs/技术栈选型.md) — 技术栈决策、选型依据、性能关键点
- [Git 工作流程](docs/Git工作流程.md) — 分支模型、提交规范、标签与 Release 流程
- [开发流程](WORKFLOW.md) — 编码、测试、发布约定
- [任务清单](TODO.md) — 分阶段里程碑与待办
- [变更日志](CHANGELOG.md) — 版本变更记录
- [AI 协作规则](AGENTS.md) — 使用 AI 编码代理时的项目约束

## 当前状态

处于设计定稿阶段，代码尚未开始。下一步：阶段 0 工程骨架与关键验证。

## 目标速览

- 仅 Windows 桌面，WiX MSI 安装版，默认安装到 `%LOCALAPPDATA%\OpenStark`
- 安装目录 `bin/` 与 `data/` 分离，配置与临时数据只写安装目录内
- Rust + gpui + gpui-component；LSP、tree-sitter、内置终端、IDEA 风格 Git、SSH/WSL 远端、标签页预览、Obsidian 式知识库
- 不做扩展机制、调试器、AI 助手、主题市场

## 性能目标

- 冷启动到可编辑 < 300ms；空载内存 < 100MB
- 10 万行文件 < 200ms 首屏，滚动稳 60fps
- 输入延迟 < 16ms 帧预算
