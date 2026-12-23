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
- [x] 补全、悬停、跳转定义、查找引用、诊断、格式化、重命名、代码操作

### 终端

- [x] 内置 PTY 终端面板：多标签、可调整大小、选择复制（ConPTY）

### Git（IDEA 风格）

- [x] 状态标色与文件监听
- [x] Commit 工具窗口（变更列表、勾选）
- [x] Diff 查看器、提交对话框
- [x] Log 提交图、分支显示与切换、Stash、回滚
- [x] 复杂操作回退 git 命令行

### 预览

- [x] WebView2 子窗口宿主与三级降级（Edge/Chrome 窗口 → gpui 原生渲染）
- [x] Markdown 预览（markdown-it + KaTeX + Mermaid + 双向滚动同步）、HTML 预览、图片查看

### 外壳

- [x] 命令面板、设置页（TOML）
- [x] 亮/暗两套主题（可跟随系统）
- [x] 可配置快捷键
- [x] 配置 schemaVersion 与启动迁移、启动清理 data/tmp

## 阶段 2：远端与知识库

- [x] openstark-agent（Linux musl 静态链接、stdio 通信、--version 校验）
- [x] WSL 工作区（优先本地 agent 经 /mnt 路径，回退上传）
- [x] SSH 工作区（cat 上传 + sha256 校验 + chmod +x、连接配置保存）
- [x] 远端文件/搜索/LSP/终端/Git 转发
- [x] 知识库：data/knowledge/ 笔记浏览、新建/重命名/删除、双链与反向链接、标签筛选、全文搜索
- [x] 知识库卸载备份提示入口

## 阶段 3：增强

- [x] 分屏、大纲/符号面板、面包屑、标签拖拽排序
- [x] 任务运行器（Maven/Gradle/npm）与运行配置
- [x] Git 增强：交互式 rebase、cherry-pick、blame、提交历史搜索
- [x] 最近项目、会话恢复、内置升级检查

## 长期

- [x] 性能回归基准（启动时间、内存、大文件、输入延迟）

## 界面优化与安装器

- [x] 可交互原型与官网原型副本同步界面变更（标签左对齐、关闭按钮悬停显隐、专注图标对齐、工具栏尺寸、设置分类、通知中心、安装向导）
- [x] 应用图标：`assets/icons/app.ico` 嵌入 exe、MSI 与快捷方式，候选图标保留在 `assets/icons/candidates/`
- [x] 安装向导：自定义安装位置对话框，浏览后自动追加 `OpenStark` 子文件夹；桌面与开始菜单快捷方式
- [x] 标签栏左对齐；关闭按钮悬停显隐并预留占位防误触；专注模式应用图标与工具栏图标对齐
- [x] 左侧工具栏收窄至 52px，图标 24px、按钮 32×32、间距更疏
- [x] 设置页 IDEA 风格分类导航与独立设置分组，补齐语言服务器路径、终端 Shell、编辑器开关与更新信息展示
- [x] 通知中心：左下角铃铛图标与历史弹层（单条删除、清空全部）；右上角浮动通知支持手动与自动关闭
- [x] 更新检查解析 GitHub Release 产物地址、发布时间与完整更新说明

## 细节优化（资源管理器 / 标签页 / Markdown / 通知）

- [x] 通知弹层与浮动通知层级高于 WebView2 预览；打开通知/菜单弹层时临时隐藏预览；点击内容区关闭通知弹层
- [x] 资源管理器仿 VS Code 交互：单击文件夹展开/选中、单击文件打开临时标签、双击固定为正式标签、按当前选中文件夹层级新建、右键菜单、悬停全名提示、空目录链合并
- [x] 资源管理器缩进（8–28px）与行高（20–36px）可在设置页外观分类中调整
- [x] 侧栏右边缘拖动调宽（180–460px）并持久化 `appearance.sidebarWidth`
- [x] 欢迎页不作为标签页，无标签时默认显示
- [x] 标签页右键菜单（关闭 / 关闭其他 / 关闭右侧 / 全部关闭 / 固定标签页）
- [x] Markdown 文件移除眼睛按钮，编辑/预览页右上角浮动模式选择器（源码 / 预览 / 分屏）
- [x] Markdown 预览点击 http/https 链接在新标签页浏览器视图打开（地址栏、后退/前进/刷新、开发人员工具）
- [x] 可交互原型与官网原型副本同步上述界面变更
