#!/usr/bin/env bash
# 同步 main 与全部标签到 Gitee 镜像仓库（https://gitee.com/PlusLZZ/OpenStark）。
#
# 本仓库使用 sha256 对象格式（GitHub），Gitee 仅支持 sha1；
# 本脚本在 target/gitee-mirror 用 fast-export/fast-import 转成 sha1 副本后再推送。
#
# 前置：Gitee 账号已添加 target/gitee-ssh/id_ed25519.pub 公钥，且私钥文件存在。
# 用法：bash scripts/sync-gitee.sh [--no-tags]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

MIRROR="target/gitee-mirror"
KEY="${GITEE_SSH_KEY:-$ROOT/target/gitee-ssh/id_ed25519}"
REMOTE="git@gitee.com:PlusLZZ/OpenStark.git"

if [ ! -f "$KEY" ]; then
  echo "缺少 SSH 私钥：$KEY（请先生成并添加公钥到 Gitee）" >&2
  exit 1
fi

rm -rf "$MIRROR"
mkdir -p "$MIRROR"
git -C "$MIRROR" init --object-format=sha1 -b main -q
git fast-export --all --signed-tags=verbatim 2>/dev/null \
  | git -C "$MIRROR" fast-import --quiet
git -C "$MIRROR" remote add gitee "$REMOTE"

export GIT_SSH_COMMAND="ssh -i '$KEY' -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile='$ROOT/target/gitee-ssh/known_hosts'"
if [ "${1:-}" = "--no-tags" ]; then
  git -C "$MIRROR" push gitee main
else
  git -C "$MIRROR" push gitee main --tags
fi

echo "已同步到 Gitee 镜像：https://gitee.com/PlusLZZ/OpenStark"
echo "提示：运行 bash scripts/release-gitee.sh 自动创建 Gitee 发行版并上传 MSI 与 SHA256SUMS.txt。"
