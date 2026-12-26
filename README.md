# OpenStark

个人自用的 Windows 桌面代码编辑器：核心能力内置、不做扩展机制，启动快、内存低、大文件流畅，覆盖 Java 全栈日常开发。

## 文档

- [官网](https://liuzz-plus.github.io/OpenStark/) — 功能、界面截图、设计取舍与安装包下载（`site/`）
- [Gitee 镜像](https://gitee.com/PlusLZZ/OpenStark) — 国内镜像仓库（代码、标签与 MSI 产物同步托管）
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

阶段 0、阶段 1、阶段 2 与阶段 3 完成：本地完整闭环（工作区文件树与 Git 状态标色、多标签编辑器、未保存确认、搜索替换（含包含/排除 glob 过滤）、Git 侧栏（分支浮层分组、本地更改文件夹树、历史分段、提交窗口 amend / 忽略空白 / 提交并推送）、Markdown/HTML/图片预览（锁定、缩放、查看源码）与三级降级、内置多会话终端、命令面板、快速打开、TOML 设置页（左侧分类）、亮/暗主题、LSP 完整能力与 tree-sitter 高亮、括号匹配、问题面板与诊断底部条）；远端工作区（`openstark-agent` musl 静态链接、WSL/SSH 连接与配置保存、SSH 私钥、远端文件/搜索（可取消与批量替换）/LSP/终端/Git 转发、目录监听防抖刷新）；知识库（`data/knowledge/` 多知识库、笔记增删改与编辑器打开、双链与反向链接、标签筛选、全文搜索、备份入口）；增强能力：左右分屏、大纲符号面板、标签拖拽重排、任务运行器（Maven/Gradle/npm 与 `tasks.toml`）、Git 增强（交互式 rebase 待办、cherry-pick、逐行 Blame、提交历史搜索）、最近项目、会话恢复、内置升级检查、大文件高亮降级与升级回滚快照。

## 目标速览

- 仅 Windows 桌面，WiX MSI 安装版，默认安装到 `%LOCALAPPDATA%\OpenStark`
- 安装目录 `bin/` 与 `data/` 分离，配置与临时数据只写安装目录内
- Rust + gpui + gpui-component；LSP、tree-sitter、内置终端、IDEA 风格 Git、SSH/WSL 远端、标签页预览、Obsidian 式知识库
- 不做扩展机制、调试器、AI 助手、主题市场

## 性能目标

- 冷启动到可编辑 < 300ms；空载内存 < 100MB
- 10 万行文件 < 200ms 首屏，滚动稳 60fps
- 输入延迟 < 16ms 帧预算
