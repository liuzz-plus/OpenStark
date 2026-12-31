# 开发流程

## 基本原则

- 文档先行：功能范围或技术方案变化时先更新 `docs/`，再改代码
- 最小改动：改动贴合现有风格与命名，不做任务未要求的功能或重构
- 先验证再铺开：GPUI、WebView2 嵌入、终端渲染等高风险点先做最小验证
- 耗时操作一律异步，不阻塞 UI 线程；新增功能对照产品定义中的性能指标

## 分支与提交

详细规则见 [Git 工作流程](docs/Git工作流程.md)。

- `main` 保持可构建、可运行；功能与修复使用短分支（`feat/<主题>`、`fix/<主题>`、`docs/<主题>`、`spike/<主题>` 等），squash 合并
- 提交信息格式：`<type>(<scope>): <一句话>`，type 取 `feat` / `fix` / `docs` / `refactor` / `perf` / `test` / `build` / `chore`
- 仅在明确要求时执行 commit / push

## 编码约定

- Rust：`cargo fmt` 格式化，`cargo clippy -- -D warnings` 无警告
- 代码注释解释「为什么」而非「做什么」，公开 API 保持文档注释
- 配置与临时数据只写安装目录 `data/`，禁止写 `%APPDATA%` 与系统临时目录
- 不引入插件/扩展运行时；能力内置
- 新增依赖须在提交信息中说明用途，优先选择活跃维护的 crate

## 测试与验证

- 改动后运行相关测试或最小验证
- 编辑器核心（文本模型、搜索、LSP 编解码、Git 状态）配单元测试
- 性能敏感改动（渲染、文本索引、滚动、搜索）需用大文件与大仓库样例验证，记录前后数据
- 每个阶段结束对照「成功标准」跑一次完整开发循环

## 版本与发布

详细流程见 [Git 工作流程](docs/Git工作流程.md)。

- 版本号遵循 SemVer：`MAJOR.MINOR.PATCH`，标签格式 `vX.Y.Z`（annotated tag）
- 发布走 `release/<版本>` 分支与 GitHub Release，变更写入 `CHANGELOG.md`
- MSI 升级使用同一 UpgradeCode + 递增 ProductVersion，只替换 `bin/`，不触碰 `data/`
- 发布前：构建 release、生成 MSI、在干净机器上验证安装/升级/卸载与 data 保留
- 远端 openstark-agent 与本地应用同版本发布，连接时校验版本并自动更新

## 文档

- `docs/` 存放产品与技术文档（中文文件名）；`docs/开发环境.md` 记录工具链、首次初始化与数据目录约定，`docs/开发与测试计划.md` 记录开发顺序与测试步骤
- 根目录 `README.md`（入口）、`TODO.md`（任务状态）、`WORKFLOW.md`（本文件）、`CHANGELOG.md`（版本变更）、`AGENTS.md`（AI 协作约束）
- 工程文件：`Cargo.toml`（workspace）、`crates/`（各模块 crate）、`installer/OpenStark.wxs`（MSI 定义）、`scripts/build-msi.ps1`（打包脚本）、`rust-toolchain.toml`（固定 Rust 版本）、`.config/dotnet-tools.json`（固定 WiX 版本）
- `docs/Git工作流程.md` 为分支、提交、标签与 Release 的详细规则
- 写文档只保留终态结论
- 任务状态变化时同步更新 `TODO.md`
