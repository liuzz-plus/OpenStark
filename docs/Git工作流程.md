# Git 工作流程

## 分支模型

单人开发 + AI 辅助，采用主线 + 短生命周期分支，不设长期 `develop`。

| 分支 | 来源 | 合并到 | 合并方式 | 用途 | 生命周期 |
|---|---|---|---|---|---|
| `main` | — | — | — | 唯一长期分支，始终可构建、可发布；禁止直接推送、force push、删除 | 长期 |
| `feat/<主题>` | `main` | `main` | Squash | 新功能 | 合并后删除 |
| `fix/<主题>` | `main` | `main` | Squash | 缺陷修复 | 合并后删除 |
| `docs/<主题>` | `main` | `main` | Squash | 文档 | 合并后删除 |
| `refactor/<主题>` `perf/<主题>` `chore/<主题>` | `main` | `main` | Squash | 重构 / 性能 / 杂务 | 合并后删除 |
| `spike/<主题>` | `main` | `main` | Squash，或记录结论后直接删除 | 限时技术验证（阶段 0 使用） | 合并或废弃后删除 |
| `release/<版本>` | `main` | `main` | Squash | 发布稳定期：版本号提升、安装包验证，只接受修复 | 发布后删除 |
| `hotfix/<版本>` | 对应发布 tag | `main` | Squash | 已发布版本的紧急修复 | 发布后删除 |

约定：

- 分支名用小写英文 kebab-case，可带序号：`feat/editor-tabs`、`fix/lsp-crash-42`
- 短分支合并前先 rebase 到最新 `main`，解决冲突后再合并
- `main` 由仓库保护规则强制禁止 force push 与删除；`release/*` 的同等限制属于团队约定，仓库层面未配置规则；标签推送后禁止移动或重打
- 所有改动通过 Pull Request（个人仓库可自审）：描述写清变更内容与验证方式，PR 标题沿用提交规范
- 合并前由 GitHub Actions（`.github/workflows/ci.yml`）运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace -- --skip ssh_ --skip wsl_`；本地仍按 `WORKFLOW.md` 跑同样检查

## 提交规范

格式：`<type>(<scope>): <摘要>`

- `type`：`feat`（新功能）、`fix`（修复）、`docs`（文档）、`refactor`（重构）、`perf`（性能）、`test`（测试）、`build`（构建/依赖/打包）、`chore`（杂务）
- `scope`：模块名，如 `editor`、`ui`、`lsp`、`terminal`、`git`、`search`、`preview`、`agent`、`installer`、`docs`；跨模块可省略
- 摘要：中文祈使句，不加句号
- 正文：解释为什么改、影响范围；标题说不清时补充，每行不超过 72 字符
- 破坏性变更：正文后另起一段 `BREAKING CHANGE: <说明>`
- 一个提交只做一件事；不提交 `target/`、`data/`、`dist/`、安装包产物

示例：

```text
feat(editor): 实现多标签与未保存提示
fix(lsp): 修复 rust-analyzer 进程退出后未重启的问题
docs: 补充 Git 工作流程
```

## 标签

- 使用 annotated tag：`v<MAJOR>.<MINOR>.<PATCH>`，版本号遵循 SemVer
- 预发布：`v0.2.0-alpha.1`、`v0.2.0-beta.1`、`v0.2.0-rc.1`
- 只在 `main` 上打标签（`release/`、`hotfix/` 先合并回 `main`）
- 标签说明写一行版本主题，详情放 `CHANGELOG.md`
- 推送：`git push origin v0.1.0`

版本与阶段对应：

| 版本 | 里程碑 |
|---|---|
| `v0.1.0` | 阶段 0 完成：工程骨架与关键验证 |
| `v0.2.0` 起 | 阶段 1 各模块阶段性交付，按里程碑递增 MINOR |
| `v1.0.0` | 阶段 1 完成：本地完整闭环，满足产品定义的成功标准 |
| `v1.x.0` | 阶段 2：远端工作区与知识库；阶段 3：增强 |
| `vX.Y.Z+1` | hotfix，仅递增 PATCH |

## Release 流程

1. 从 `main` 创建 `release/<版本>` 分支
2. 更新 `CHANGELOG.md`：将本次内容从 `Unreleased` 移到对应版本标题并写日期
3. 核对 `TODO.md`：本次完成的阶段项勾选
4. 同步版本号：workspace `Cargo.toml`、安装包 `ProductVersion`、`openstark-agent` 版本（与本地同版本）
5. 本地验证：`cargo fmt --check`、`cargo clippy -- -D warnings`、`cargo test`、`cargo build --release`、生成 MSI
6. 在干净机器验证：全新安装、旧版升级（`data/` 保留）、卸载（默认保留 data 并有知识库备份提示）
7. 通过 PR 将 `release/<版本>` 以 Squash 方式合并到 `main`
8. 在 `main` 合并提交上创建 annotated tag 并推送
9. 创建 GitHub Release：标题 `vX.Y.Z`，正文取自 `CHANGELOG.md` 对应版本，附件为 `OpenStark-<版本>-x64.msi` 与 `SHA256SUMS.txt`；预发布勾选 Pre-release
10. 同步 Gitee 镜像并发布：`bash scripts/release-gitee.sh`（推送 `main` 与标签，按 tag 创建/更新发行版并上传 MSI 与 `SHA256SUMS.txt`；需配置 `data/gitee-token` 或 `GITEE_TOKEN`，步骤见 `docs/开发环境.md`）
11. 删除 `release/<版本>` 分支

## Hotfix 流程

1. 从对应版本 tag 创建 `hotfix/<版本>`，仅包含最小修复
2. 按 Release 流程第 2–6 步更新 `CHANGELOG.md`、递增 PATCH、验证安装包
3. 通过 PR 以 Squash 方式合并回 `main`，在 `main` 上打新 tag 并发布 GitHub Release
4. 删除 `hotfix/<版本>` 分支

## 回滚策略

- 已发布的 tag 与 GitHub Release 默认不删除、不重写；确需清理历史版本时，先在仓库设置中确认该 tag 不再用于发布（GitHub 的不可变发布机制会在 Release 被删除后永久占用该 tag）
- 发布版本存在严重问题时，发新 PATCH（hotfix），并在 GitHub Release 说明问题与建议版本
- 用户侧回滚：安装目录 `data/rollback/<version>/` 保留的上一版二进制

## GitHub 仓库设置

- `main` 保护分支（对管理员同样生效）：禁止 force push 与删除；要求通过 PR 合并（0 个必需审批，可自审自合）；要求线性历史
- 合并方式仅允许 Squash；PR 合并后自动删除源分支；禁用 Rebase merge 与 Merge commit
- Squash 提交标题取 PR 标题，正文取提交信息（PR 标题与提交规范一致）
- Topics：`code-editor`、`rust`、`windows`、`gpui`、`ide`、`java`
- Releases 附件统一 MSI + `SHA256SUMS.txt`，`openstark-agent` 随安装包内置
- 国内镜像仓库 https://gitee.com/PlusLZZ/OpenStark （镜像仓库仅作分发，开发与 PR 仍在 GitHub）
- 合并前检查通过要求（CI fmt / clippy / test 通过）
