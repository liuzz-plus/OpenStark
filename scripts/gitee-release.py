#!/usr/bin/env python
"""在 Gitee 镜像仓库创建/更新发行版并上传 MSI 与校验文件（幂等，可重复执行）。

用法：
    python scripts/gitee-release.py [--version v0.0.5] [--dry-run]

令牌来源（按优先级）：
    1. 环境变量 GITEE_TOKEN
    2. 本地文件 data/gitee-token（只存令牌本身，已被 .gitignore 忽略）
    3. 本地文件 target/gitee-token

Gitee 私人令牌需要 `projects` 权限（在 https://gitee.com/profile/personal_access_tokens 生成）。
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OWNER = "PlusLZZ"
REPO = "OpenStark"
API = os.environ.get("GITEE_API", "https://gitee.com/api/v5")
WEB = f"https://gitee.com/{OWNER}/{REPO}"


def find_token() -> str:
    token = os.environ.get("GITEE_TOKEN", "").strip()
    if token:
        return token
    for rel in ("data/gitee-token", "target/gitee-token"):
        path = ROOT / rel
        if path.is_file():
            token = path.read_text(encoding="utf-8").strip()
            if token:
                return token
    sys.exit(
        "缺少 Gitee 私人令牌：请设置环境变量 GITEE_TOKEN，"
        "或把令牌写入 data/gitee-token（该文件已被 .gitignore 忽略）。\n"
        "令牌生成入口：https://gitee.com/profile/personal_access_tokens（需勾选 projects 权限）"
    )


def workspace_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    block = text.split("[workspace.package]", 1)[1]
    match = re.search(r'^version\s*=\s*"([^"]+)"', block, re.M)
    if not match:
        sys.exit("无法从 Cargo.toml 读取 workspace 版本")
    return match.group(1)


def changelog_section(version: str) -> str:
    text = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
    pattern = re.compile(r"^## \[" + re.escape(version) + r"\][^\n]*\n(.*?)(?=^## \[|\Z)", re.M | re.S)
    match = pattern.search(text)
    if not match:
        sys.exit(f"CHANGELOG.md 中找不到版本 {version} 的章节")
    body = match.group(1).strip()
    header = re.search(r"^## \[[^\]]+\] - ([0-9-]+)", text[match.start():], re.M)
    date = header.group(1) if header else ""
    title = f"## {version} - {date}" if date else f"## {version}"
    return f"{title}\n{body}"


def ensure_checksums(msi: Path) -> Path:
    sums = ROOT / "dist" / "SHA256SUMS.txt"
    digest = hashlib.sha256(msi.read_bytes()).hexdigest()
    line = f"{digest} *{msi.name}\n"
    if sums.is_file() and sums.read_text(encoding="utf-8").strip() == line.strip():
        return sums
    sums.write_text(line, encoding="utf-8")
    return sums


def api(method: str, path: str, token: str, body=None, content_type: str | None = None):
    """调用 Gitee OpenAPI。写接口先按 JSON 提交，若被拒绝（400/415/422）再改用表单参数重试。"""
    query = urllib.parse.urlencode({"access_token": token})
    url = f"{API}{path}?{query}"
    attempts = []
    if body is not None:
        attempts.append(("application/json", json.dumps(body).encode("utf-8")))
        if method in ("POST", "PATCH", "PUT"):
            attempts.append(
                ("application/x-www-form-urlencoded", urllib.parse.urlencode(body).encode("utf-8"))
            )
    else:
        attempts.append((None, b"" if method in ("POST", "PATCH") else None))
    last_error = None
    for content, data in attempts:
        headers = {"Accept": "application/json", "User-Agent": "OpenStark-release-script"}
        if content:
            headers["Content-Type"] = content_type or content
        request = urllib.request.Request(url, data=data, headers=headers, method=method)
        try:
            with urllib.request.urlopen(request, timeout=120) as resp:
                raw = resp.read()
                return json.loads(raw) if raw else None
        except urllib.error.HTTPError as err:
            detail = err.read().decode("utf-8", "replace")[:400]
            last_error = (err.code, detail)
            if content == "application/x-www-form-urlencoded" or err.code not in (400, 415, 422):
                break
        except urllib.error.URLError as err:
            sys.exit(f"Gitee API {method} {path} 网络错误：{err.reason}")
    code, detail = last_error
    sys.exit(f"Gitee API {method} {path} 失败：HTTP {code} {detail}")


def upload_attachment(release_id: int, path: Path, token: str) -> dict:
    boundary = "----openstark" + os.urandom(8).hex()
    head = (
        f"--{boundary}\r\n"
        f'Content-Disposition: form-data; name="access_token"\r\n\r\n'
        f"{token}\r\n"
        f"--{boundary}\r\n"
        f'Content-Disposition: form-data; name="file"; filename="{path.name}"\r\n'
        f"Content-Type: application/octet-stream\r\n\r\n"
    ).encode("utf-8")
    tail = f"\r\n--{boundary}--\r\n".encode("utf-8")
    body = head + path.read_bytes() + tail
    query = urllib.parse.urlencode({"access_token": token})
    url = f"{API}/repos/{OWNER}/{REPO}/releases/{release_id}/attach_files?{query}"
    request = urllib.request.Request(
        url,
        data=body,
        method="POST",
        headers={
            "Content-Type": f"multipart/form-data; boundary={boundary}",
            "Accept": "application/json",
            "User-Agent": "OpenStark-release-script",
        },
    )
    try:
        with urllib.request.urlopen(request, timeout=600) as resp:
            return json.loads(resp.read())
    except urllib.error.HTTPError as err:
        detail = err.read().decode("utf-8", "replace")[:400]
        sys.exit(f"上传 {path.name} 失败：HTTP {err.code} {detail}")


def main() -> int:
    parser = argparse.ArgumentParser(description="Gitee 镜像发行版（幂等）")
    parser.add_argument("--version", help="版本号或 tag（默认取 Cargo.toml workspace 版本，自动补 v 前缀）")
    parser.add_argument("--dry-run", action="store_true", help="只打印将执行的步骤，不调用写接口")
    args = parser.parse_args()

    version = workspace_version()
    raw = args.version or f"v{version}"
    if raw.startswith(("v", "V")):
        version = raw[1:]
    tag = f"v{version}"

    msi = ROOT / "dist" / f"OpenStark-{version}-x64.msi"
    if not msi.is_file():
        sys.exit(f"缺少安装包：{msi}（先执行 scripts/build-msi.ps1）")
    sums = ensure_checksums(msi)
    assets = [msi, sums]
    body = changelog_section(version)

    if args.dry_run:
        print(f"[dry-run] 仓库: {WEB}")
        print(f"[dry-run] 发行版: 标签 {tag}，标题 {tag}，目标 main")
        for a in assets:
            print(f"[dry-run] 附件: {a.name} ({a.stat().st_size} 字节)")
        print(f"[dry-run] 说明正文 {len(body)} 字符，取自 CHANGELOG.md")
        return 0

    token = find_token()
    base = f"/repos/{OWNER}/{REPO}"

    release = api("GET", f"{base}/releases/tags/{urllib.parse.quote(tag)}", token)
    if release:
        release_id = release["id"]
        print(f"发行版已存在（id={release_id}），更新标题与说明")
        api("PATCH", f"{base}/releases/{release_id}", token, {
            "tag_name": tag,
            "name": tag,
            "body": body,
            "prerelease": False,
        })
    else:
        print(f"创建发行版 {tag}")
        release = api("POST", f"{base}/releases", token, {
            "tag_name": tag,
            "name": tag,
            "body": body,
            "prerelease": False,
            "target_commitish": "main",
        })
        release_id = release["id"]

    existing = api("GET", f"{base}/releases/{release_id}/attach_files", token) or []
    by_name = {item["name"]: item for item in existing}

    for asset in assets:
        old = by_name.get(asset.name)
        if old and old.get("size") == asset.stat().st_size:
            print(f"附件已存在且大小一致，跳过：{asset.name}（{asset.stat().st_size} 字节）")
            continue
        if old:
            print(f"附件大小变化，先删除旧附件：{asset.name}")
            api("DELETE", f"{base}/releases/{release_id}/attach_files/{old['id']}", token)
        uploaded = upload_attachment(release_id, asset, token)
        print(f"已上传：{uploaded.get('name')} -> {uploaded.get('browser_download_url')}")

    print(f"发行版：{WEB}/releases/tag/{tag}")
    for item in (api("GET", f"{base}/releases/{release_id}/attach_files", token) or []):
        print(f"  {item['name']} ({item['size']} 字节) {item['browser_download_url']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
