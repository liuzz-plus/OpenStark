# 任务清单

状态标记：`[ ]` 未开始、`[~]` 进行中、`[x]` 完成。完成项保留在本轮里程碑中，不跨阶段累积。

## 阶段 0：工程骨架与关键验证

- [x] 初始化 Cargo workspace 与基础模块划分（app、ui、editor-core、lsp、terminal、git、search、preview、agent）
- [x] gpui 窗口与 DX11 渲染跑通
- [x] 大文件滚动与 IME 输入验证
- [x] WebView2 嵌入 gpui 窗口验证（句柄获取、子窗口层级、焦点转发、DPI 缩放、窗口缩放同步）
- [x] 终端渲染验证（alacritty_terminal + portable-pty）
- [x] WiX MSI 安装包骨架：bin/ 与 data/ 分离、MajorUpgrade、卸载保留 data 与备份提示

## 阶段 1：本地完整闭环

### 编辑核心

- [x] TextBuffer trait + ropey 实现（行索引、UTF-8/UTF-16 映射、撤销重做快照）
- [x] 多标签、未保存提示
- [x] 撤销重做、多光标、查找替换、括号匹配、自动缩进、列选择
- [x] 视口虚拟化与字形缓存

### 文件与搜索

- [x] 打开文件夹、文件树、新建/重命名/删除
- [x] 快速打开（模糊匹配）、文件监听自动刷新
- [x] 全文搜索/替换（grep-searcher + ignore，可取消、按目录与 glob 过滤）

### 语法高亮

- [x] tree-sitter 增量解析与脏区间重解析
- [x] 语法包：Java、TypeScript/JavaScript、HTML/CSS、JSON、XML、Markdown、YAML（视口内高亮）

### LSP

- [x] LSP 客户端（lsp-types + JSON-RPC 传输）
- [x] 适配语言服务器：jdtls、typescript-language-server、HTML/CSS、JSON（探测本机环境，不内置运行时）
- [~] 补全、悬停、跳转定义、查找引用、诊断、格式化、重命名、代码操作（补全/悬停/跳转定义/诊断/代码操作已接入；引用、格式化、重命名待接）

### 终端

- [~] 内置 PTY 终端面板：多标签、可调整大小、选择复制（ConPTY）（单终端标签、选择复制、视口自适应已接入；多会话列表与拖拽调整大小待补）

### Git（IDEA 风格）

- [~] 状态标色与文件监听（文件监听触发刷新已接入；文件树状态标色待补）
- [~] Commit 工具窗口（变更列表、勾选）（变更列表、提交、Diff 已接入；逐项勾选待补）
- [x] Diff 查看器、提交对话框
- [x] Log 提交图、分支显示与切换、Stash、回滚
- [ ] 复杂操作回退 git 命令行

### 预览

- [~] WebView2 子窗口宿主与三级降级（Edge/Chrome 窗口 → gpui 原生渲染）（WebView2 + gpui 原生降级已接入；Edge/Chrome 窗口降级待补）
- [~] Markdown 预览（markdown-it + KaTeX + Mermaid + 双向滚动同步）、HTML 预览、图片查看（markdown + KaTeX + Mermaid + 图片预览已接入；双向滚动同步为单向按钮）

### 外壳

- [x] 命令面板、设置页（TOML）
- [x] 亮/暗两套主题（可跟随系统）
- [ ] 可配置快捷键
- [ ] 配置 schemaVersion 与启动迁移、启动清理 data/tmp

## 阶段 2：远端与知识库

- [ ] openstark-agent（Linux musl 静态链接、stdio 通信、--version 校验）
- [ ] WSL 工作区（优先本地 agent 经 /mnt 路径，回退上传）
- [ ] SSH 工作区（cat 上传 + sha256 校验 + chmod +x、连接配置保存）
- [ ] 远端文件/搜索/LSP/终端/Git 转发
- [ ] 知识库：data/knowledge/ 笔记浏览、新建/重命名/删除、双链与反向链接、标签筛选、全文搜索
- [ ] 知识库卸载备份提示入口

## 阶段 3：增强

- [ ] 分屏、大纲/符号面板、面包屑、标签拖拽排序
- [ ] 任务运行器（Maven/Gradle/npm）与运行配置
- [ ] Git 增强：交互式 rebase、cherry-pick、blame、提交历史搜索
- [ ] 最近项目、会话恢复、内置升级检查

## 长期

- [ ] 性能回归基准（启动时间、内存、大文件、输入延迟）
