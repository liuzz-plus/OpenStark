#!/usr/bin/env bash
# 一键 Gitee 发版：同步 main 与全部标签到 Gitee 镜像，再创建/更新发行版并上传 MSI 与校验文件。
#
# 前置：
#   1. target/gitee-ssh/id_ed25519 已添加到 Gitee 账号（见 scripts/sync-gitee.sh）
#   2. 已配置 Gitee 私人令牌：环境变量 GITEE_TOKEN，或写入 data/gitee-token
#      （https://gitee.com/profile/personal_access_tokens 生成，勾选 projects 权限）
#   3. 已构建 dist/OpenStark-<版本>-x64.msi（scripts/build-msi.ps1）
#
# 用法：bash scripts/release-gitee.sh [--version vX.Y.Z] [--dry-run]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

bash "$ROOT/scripts/sync-gitee.sh"
python "$ROOT/scripts/gitee-release.py" "$@"
