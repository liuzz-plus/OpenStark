//! 内置升级检查：通过 WinHTTP 请求 Gitee 镜像 / GitHub Releases 最新版本并比较 SemVer。

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 最近一次检查结果缓存（`<data>/state/upgrade.toml`）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UpgradeState {
    /// 上次检查时间（Unix 秒）。
    pub checked_at: i64,
    /// 最新版本号（如 `0.2.0`）。
    pub latest_version: String,
    /// 下载页面地址。
    pub url: String,
    /// 版本说明。
    pub notes: String,
    /// 发布产物（MSI）下载地址。
    #[serde(default)]
    pub download_url: String,
    /// 发布时间（ISO 8601）。
    #[serde(default)]
    pub published_at: String,
}

impl UpgradeState {
    /// 缓存文件路径。
    pub fn path(data_dir: &std::path::Path) -> std::path::PathBuf {
        data_dir.join("state").join("upgrade.toml")
    }

    /// 从数据目录加载。
    pub fn load(data_dir: &std::path::Path) -> Self {
        std::fs::read_to_string(Self::path(data_dir))
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// 保存到数据目录。
    pub fn save(&self, data_dir: &std::path::Path) {
        let path = Self::path(data_dir);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = toml::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }

    /// 检查是否在 `min_interval` 内已检查过。
    pub fn is_fresh(&self, now: i64, min_interval_secs: i64) -> bool {
        self.checked_at > 0 && now - self.checked_at < min_interval_secs
    }
}

/// 升级检查结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpgradeCheck {
    /// 是否有新版本。
    pub available: bool,
    /// 最新版本号（规范化后）。
    pub latest: String,
    /// 下载页面。
    pub url: String,
    /// 版本说明。
    pub notes: String,
    /// 发布产物（MSI）下载地址。
    pub download_url: String,
    /// 发布时间（ISO 8601）。
    pub published_at: String,
}

/// GitHub Release 解析结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// 标签名（如 `v1.2.1`）。
    pub tag: String,
    /// 发布页面地址。
    pub url: String,
    /// 版本说明（Release 正文）。
    pub notes: String,
    /// MSI 产物下载地址。
    pub asset_url: String,
    /// 发布时间（ISO 8601）。
    pub published_at: String,
}

/// 解析 `v0.2.0` 这类版本号并比较：返回 `None` 表示格式无效。
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let trimmed = text.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// 版本比较：`a > b` 返回 `Ordering::Greater`。
pub fn compare_versions(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    let left = parse_version(a)?;
    let right = parse_version(b)?;
    Some(left.cmp(&right))
}

/// 当前版本号（workspace 版本）。
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// 解析 Release API 响应（GitHub Releases 与 Gitee OpenAPI v5 字段兼容）。
pub fn parse_release(body: &str) -> anyhow::Result<ReleaseInfo> {
    let value: serde_json::Value = serde_json::from_str(body)?;
    let tag = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    if tag.is_empty() {
        anyhow::bail!("响应缺少 tag_name");
    }
    let url = value
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    let notes = value
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    let published_at = value
        .get("published_at")
        .or_else(|| value.get("created_at"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    // 发布产物：优先选择 x64 MSI，其次任意 MSI
    let mut asset_url = String::new();
    if let Some(assets) = value.get("assets").and_then(|v| v.as_array()) {
        let pick = |prefer_x64: bool| {
            assets.iter().find_map(|asset| {
                let name = asset
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let lower = name.to_lowercase();
                if !lower.ends_with(".msi") || (prefer_x64 && !lower.contains("x64")) {
                    return None;
                }
                asset
                    .get("browser_download_url")
                    .and_then(|v| v.as_str())
                    .map(ToOwned::to_owned)
            })
        };
        asset_url = pick(true).or_else(|| pick(false)).unwrap_or_default();
    }
    Ok(ReleaseInfo {
        tag,
        url,
        notes,
        asset_url,
        published_at,
    })
}

/// 请求 Release API 并解析最新版本。
///
/// `api_url` 为 JSON 地址，例如 Gitee `/api/v5/repos/<owner>/<repo>/releases/latest`
/// 或 GitHub `api.github.com/repos/<owner>/<repo>/releases/latest`。
/// Gitee 响应没有 `html_url`，按 API 地址推导发布页地址。
pub fn fetch_latest_release(api_url: &str) -> anyhow::Result<ReleaseInfo> {
    let body = http_get(api_url)?;
    let mut release = parse_release(&body)?;
    if release.url.is_empty()
        && let Some(url) = derive_release_page_url(api_url, &release.tag)
    {
        release.url = url;
    }
    Ok(release)
}

/// Gitee OpenAPI 响应不含发布页地址，按 API 地址推导：
/// `https://gitee.com/api/v5/repos/owner/repo/releases/latest` → `https://gitee.com/owner/repo/releases/tag/<tag>`。
fn derive_release_page_url(api_url: &str, tag: &str) -> Option<String> {
    let (scheme, rest) = api_url.split_once("://")?;
    let (host, path) = rest.split_once('/')?;
    let repo = path.strip_prefix("api/v5/repos/")?;
    let mut parts = repo.split('/');
    let owner = parts.next()?;
    let name = parts.next()?;
    if owner.is_empty() || name.is_empty() {
        return None;
    }
    Some(format!(
        "{scheme}://{host}/{owner}/{name}/releases/tag/{tag}"
    ))
}

/// 请求 Release API 并返回原始 JSON 文本（供检查流程注入使用）。
pub fn fetch_release_body(api_url: &str) -> anyhow::Result<String> {
    http_get(api_url)
}

/// 依次尝试多个 Release API 地址（Gitee 镜像优先，GitHub 备用），返回首个成功结果。
pub fn fetch_latest_release_with_fallback(api_urls: &[String]) -> anyhow::Result<ReleaseInfo> {
    let mut last_err = None;
    for api_url in api_urls {
        match fetch_latest_release(api_url) {
            Ok(release) => return Ok(release),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("没有可用的更新源")))
}

/// 把 Gitee 镜像与 GitHub 主仓库的发行版下载地址互转。
fn alternate_download_url(url: &str) -> Option<String> {
    let gitee_prefix = "https://gitee.com/PlusLZZ/OpenStark/releases/download/";
    let github_prefix = "https://github.com/liuzz-plus/OpenStark/releases/download/";
    if let Some(rest) = url.strip_prefix(gitee_prefix) {
        return Some(format!("{github_prefix}{rest}"));
    }
    if let Some(rest) = url.strip_prefix(github_prefix) {
        return Some(format!("{gitee_prefix}{rest}"));
    }
    None
}

/// 安装包下载地址候选：Gitee 镜像优先，GitHub 主仓库备用。
///
/// 传入任一镜像/主仓库下载地址时都会补齐另一侧；已是 Gitee 地址则顺序为 Gitee → GitHub，
/// 否则（如来自旧缓存或 GitHub API）顺序为对应 Gitee → 原地址。
pub fn download_candidates(primary: &str) -> Vec<String> {
    if primary.is_empty() {
        return Vec::new();
    }
    let candidate = alternate_download_url(primary);
    if primary.contains("github.com") {
        let mut urls: Vec<String> = candidate.into_iter().collect();
        urls.push(primary.to_owned());
        urls
    } else {
        let mut urls = vec![primary.to_owned()];
        urls.extend(candidate);
        urls
    }
}

/// 按候选地址依次下载安装包，失败时自动切换到下一个地址；返回实际成功的地址。
///
/// 下载先写入同目录的 `.part` 临时文件，全部字节完整落盘后才替换目标文件；
/// 全部地址失败时清理 `.part` 并保留已有的目标文件（重试失败不会删掉上次下好的安装包）。
pub fn download_with_fallback(
    urls: &[String],
    dest: &std::path::Path,
    progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> anyhow::Result<String> {
    download_with_fallback_with(urls, dest, &|url, path| download_file(url, path, progress))
}

/// `download_with_fallback` 的通用实现：`download` 把地址内容写入给定路径并返回是否成功。
fn download_with_fallback_with(
    urls: &[String],
    dest: &std::path::Path,
    download: &dyn Fn(&str, &std::path::Path) -> anyhow::Result<()>,
) -> anyhow::Result<String> {
    if urls.is_empty() {
        anyhow::bail!("没有可用的安装包下载地址");
    }
    let file_name = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "OpenStark-x64.msi".to_owned());
    let part = dest.with_file_name(format!("{file_name}.part"));
    let mut last_err = None;
    for url in urls {
        if part.exists() {
            let _ = std::fs::remove_file(&part);
        }
        match download(url, &part) {
            Ok(()) => {
                if dest.exists() {
                    let _ = std::fs::remove_file(dest);
                }
                match std::fs::rename(&part, dest) {
                    Ok(()) => return Ok(url.clone()),
                    Err(err) => {
                        let _ = std::fs::remove_file(&part);
                        return Err(anyhow::anyhow!("保存安装包失败: {err}"));
                    }
                }
            }
            Err(err) => {
                let _ = std::fs::remove_file(&part);
                last_err = Some(err);
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("没有可用的安装包下载地址")))
}

/// 对比最新版本与当前版本，生成检查结果。
pub fn evaluate(current: &str, tag: &str, url: &str, notes: &str) -> UpgradeCheck {
    evaluate_release(
        current,
        &ReleaseInfo {
            tag: tag.to_owned(),
            url: url.to_owned(),
            notes: notes.to_owned(),
            asset_url: String::new(),
            published_at: String::new(),
        },
    )
}

/// 用完整的 Release 信息生成检查结果。
pub fn evaluate_release(current: &str, release: &ReleaseInfo) -> UpgradeCheck {
    let latest = release.tag.trim().trim_start_matches(['v', 'V']).to_owned();
    let available = compare_versions(&latest, current)
        .map(|ordering| ordering == std::cmp::Ordering::Greater)
        .unwrap_or(false);
    UpgradeCheck {
        available,
        latest,
        url: release.url.clone(),
        notes: release.notes.clone(),
        download_url: release.asset_url.clone(),
        published_at: release.published_at.clone(),
    }
}

/// 静默更新状态缓存（启动时调用；失败不提示）。
pub fn maybe_refresh_cache(data_dir: &std::path::Path, api_url: &str) {
    let state = UpgradeState::load(data_dir);
    let now = now_secs();
    if state.is_fresh(now, 24 * 3600) {
        return;
    }
    if let Ok(release) = fetch_latest_release(api_url) {
        let latest = release.tag.trim().trim_start_matches(['v', 'V']).to_owned();
        let next = UpgradeState {
            checked_at: now,
            latest_version: latest,
            url: release.url,
            notes: release.notes,
            download_url: release.asset_url,
            published_at: release.published_at,
        };
        next.save(data_dir);
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// 通过 WinHTTP 发起 GET 请求，返回响应体文本。
#[cfg(target_os = "windows")]
fn http_get(url: &str) -> anyhow::Result<String> {
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest,
    };
    use windows::core::PCWSTR;

    let (https, host, path) = split_url(url)?;
    let host_wide: Vec<u16> = host.encode_utf16().chain(std::iter::once(0)).collect();
    let path_wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let agent: Vec<u16> = "OpenStark"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: 所有句柄与字符串在调用期间有效；失败路径逐一关闭句柄。
    unsafe {
        let session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            anyhow::bail!("WinHttpOpen 失败");
        }
        let connect = WinHttpConnect(
            session,
            PCWSTR(host_wide.as_ptr()),
            if https { 443 } else { 80 },
            0,
        );
        if connect.is_null() {
            let _ = WinHttpCloseHandle(session);
            anyhow::bail!("WinHttpConnect 失败");
        }
        let flags = if https {
            WINHTTP_FLAG_SECURE
        } else {
            windows::Win32::Networking::WinHttp::WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let request = WinHttpOpenRequest(
            connect,
            PCWSTR::null(),
            PCWSTR(path_wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if request.is_null() {
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            anyhow::bail!("WinHttpOpenRequest 失败");
        }
        // WinHttpSendRequest 的 headers 长度按切片长度传入，不能包含结尾 NUL
        let headers: Vec<u16> = "Accept: application/vnd.github+json\r\nUser-Agent: OpenStark\r\n"
            .encode_utf16()
            .collect();
        let send = WinHttpSendRequest(request, Some(&headers), None, 0, 0, 0);
        let mut result = Ok(());
        if send.is_err() {
            result = Err(anyhow::anyhow!("WinHttpSendRequest 失败"));
        } else if let Err(err) = WinHttpReceiveResponse(request, std::ptr::null_mut()) {
            result = Err(anyhow::anyhow!("WinHttpReceiveResponse 失败: {err}"));
        }
        let mut body = String::new();
        if result.is_ok() {
            let mut status: u32 = 0;
            let mut status_len = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut core::ffi::c_void),
                &mut status_len,
                std::ptr::null_mut(),
            );
            if !(200..300).contains(&status) {
                result = Err(anyhow::anyhow!("HTTP {status}"));
            }
            if result.is_ok() {
                let mut bytes: Vec<u8> = Vec::new();
                loop {
                    let mut available: u32 = 0;
                    if WinHttpQueryDataAvailable(request, &mut available).is_err() {
                        result = Err(anyhow::anyhow!("WinHttpQueryDataAvailable 失败"));
                        break;
                    }
                    if available == 0 {
                        break;
                    }
                    let mut buffer = vec![0u8; available as usize];
                    let mut read: u32 = 0;
                    if WinHttpReadData(
                        request,
                        buffer.as_mut_ptr() as *mut core::ffi::c_void,
                        available,
                        &mut read,
                    )
                    .is_err()
                    {
                        result = Err(anyhow::anyhow!("WinHttpReadData 失败"));
                        break;
                    }
                    if read == 0 {
                        break;
                    }
                    buffer.truncate(read as usize);
                    bytes.extend_from_slice(&buffer);
                    if bytes.len() > 256 * 1024 {
                        break;
                    }
                }
                body = String::from_utf8_lossy(&bytes).into_owned();
            }
        }
        let _ = WinHttpCloseHandle(request);
        let _ = WinHttpCloseHandle(connect);
        let _ = WinHttpCloseHandle(session);
        result?;
        Ok(body)
    }
}

/// 下载进度百分比（0–100）；总大小未知时返回 `None`。
pub fn progress_percent(received: u64, total: u64) -> Option<u8> {
    if total == 0 {
        return None;
    }
    Some(((received.min(total) * 100 / total) as u8).min(100))
}

/// 下载二进制文件到 `dest`，按已读字节与 Content-Length 总大小调用 `progress`（总大小未知时为 0）。
///
/// 响应提前结束、实际字节少于 Content-Length 时按失败返回，交由调用方切换备用地址。
#[cfg(target_os = "windows")]
pub fn download_file(
    url: &str,
    dest: &std::path::Path,
    progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> anyhow::Result<()> {
    use std::io::Write as _;

    use windows::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_FLAG_NUMBER64, WINHTTP_QUERY_STATUS_CODE,
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest,
    };
    use windows::core::PCWSTR;

    let (https, host, path) = split_url(url)?;
    let host_wide: Vec<u16> = host.encode_utf16().chain(std::iter::once(0)).collect();
    let path_wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let agent: Vec<u16> = "OpenStark"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create(dest)?;
    // SAFETY: 句柄与字符串在调用期间有效，失败路径逐一关闭句柄。
    unsafe {
        let session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            anyhow::bail!("WinHttpOpen 失败");
        }
        let connect = WinHttpConnect(
            session,
            PCWSTR(host_wide.as_ptr()),
            if https { 443 } else { 80 },
            0,
        );
        if connect.is_null() {
            let _ = WinHttpCloseHandle(session);
            anyhow::bail!("WinHttpConnect 失败");
        }
        let flags = if https {
            WINHTTP_FLAG_SECURE
        } else {
            windows::Win32::Networking::WinHttp::WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let request = WinHttpOpenRequest(
            connect,
            PCWSTR::null(),
            PCWSTR(path_wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if request.is_null() {
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            anyhow::bail!("WinHttpOpenRequest 失败");
        }
        let headers: Vec<u16> = "Accept: application/octet-stream\r\nUser-Agent: OpenStark\r\n"
            .encode_utf16()
            .collect();
        let mut result = Ok(());
        if WinHttpSendRequest(request, Some(&headers), None, 0, 0, 0).is_err() {
            result = Err(anyhow::anyhow!("WinHttpSendRequest 失败"));
        } else if let Err(err) = WinHttpReceiveResponse(request, std::ptr::null_mut()) {
            result = Err(anyhow::anyhow!("WinHttpReceiveResponse 失败: {err}"));
        }
        if result.is_ok() {
            let mut status: u32 = 0;
            let mut status_len = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut core::ffi::c_void),
                &mut status_len,
                std::ptr::null_mut(),
            );
            if !(200..300).contains(&status) {
                result = Err(anyhow::anyhow!("HTTP {status}"));
            }
        }
        if result.is_ok() {
            let mut expected: u64 = 0;
            let mut expected_size = std::mem::size_of::<u64>() as u32;
            let _ = WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER64,
                PCWSTR::null(),
                Some(&mut expected as *mut u64 as *mut core::ffi::c_void),
                &mut expected_size,
                std::ptr::null_mut(),
            );
            progress(0, expected);
            let mut total: u64 = 0;
            loop {
                let mut available: u32 = 0;
                if WinHttpQueryDataAvailable(request, &mut available).is_err() {
                    result = Err(anyhow::anyhow!("WinHttpQueryDataAvailable 失败"));
                    break;
                }
                if available == 0 {
                    break;
                }
                let mut buffer = vec![0u8; available as usize];
                let mut read: u32 = 0;
                if WinHttpReadData(
                    request,
                    buffer.as_mut_ptr() as *mut core::ffi::c_void,
                    available,
                    &mut read,
                )
                .is_err()
                {
                    result = Err(anyhow::anyhow!("WinHttpReadData 失败"));
                    break;
                }
                if read == 0 {
                    break;
                }
                buffer.truncate(read as usize);
                if let Err(err) = file.write_all(&buffer) {
                    result = Err(anyhow::anyhow!("写入安装包失败: {err}"));
                    break;
                }
                total += read as u64;
                progress(total, expected);
            }
            if result.is_ok() && expected > 0 && total < expected {
                result = Err(anyhow::anyhow!("下载不完整（{total} / {expected} 字节）"));
            }
        }
        let _ = WinHttpCloseHandle(request);
        let _ = WinHttpCloseHandle(connect);
        let _ = WinHttpCloseHandle(session);
        result?;
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn download_file(
    _url: &str,
    _dest: &std::path::Path,
    _progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> anyhow::Result<()> {
    anyhow::bail!("应用内下载仅支持 Windows")
}

#[cfg(not(target_os = "windows"))]
fn http_get(_url: &str) -> anyhow::Result<String> {
    anyhow::bail!("升级检查仅支持 Windows")
}

fn split_url(url: &str) -> anyhow::Result<(bool, String, String)> {
    let (https, rest) = if let Some(rest) = url.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = url.strip_prefix("http://") {
        (false, rest)
    } else {
        anyhow::bail!("仅支持 http/https 地址");
    };
    let (host, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    if host.is_empty() {
        anyhow::bail!("URL 缺少主机名");
    }
    Ok((https, host.to_owned(), path.to_owned()))
}

/// 用于测试的可注入 HTTP 请求函数。
pub type HttpFetcher = Box<dyn Fn(&str) -> anyhow::Result<String> + Send + Sync>;

/// 用注入的 fetcher 执行检查并更新缓存（测试用）。
pub fn check_with(
    data_dir: &std::path::Path,
    api_url: &str,
    fetcher: &(dyn Fn(&str) -> anyhow::Result<String> + Send + Sync),
) -> anyhow::Result<UpgradeCheck> {
    let body = fetcher(api_url)?;
    let mut release = parse_release(&body)?;
    if release.url.is_empty()
        && let Some(url) = derive_release_page_url(api_url, &release.tag)
    {
        release.url = url;
    }
    let check = evaluate_release(current_version(), &release);
    let state = UpgradeState {
        checked_at: now_secs(),
        latest_version: check.latest.clone(),
        url: check.url.clone(),
        notes: check.notes.clone(),
        download_url: check.download_url.clone(),
        published_at: check.published_at.clone(),
    };
    state.save(data_dir);
    Ok(check)
}

/// 按优先级依次请求多个 Release API，首个成功的结果写入检查缓存。
pub fn check_with_fallback(
    data_dir: &std::path::Path,
    api_urls: &[String],
    fetcher: &(dyn Fn(&str) -> anyhow::Result<String> + Send + Sync),
) -> anyhow::Result<UpgradeCheck> {
    let mut last_err = None;
    for api_url in api_urls {
        match check_with(data_dir, api_url, fetcher) {
            Ok(check) => return Ok(check),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("没有可用的更新源")))
}

#[cfg(test)]
mod tests {
    use super::{
        UpgradeState, check_with, compare_versions, evaluate, parse_release, parse_version,
    };

    #[test]
    fn parses_and_compares_versions() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("0.1"), Some((0, 1, 0)));
        assert!(compare_versions("1.2.10", "1.2.3").unwrap().is_gt());
        assert!(compare_versions("0.1.0", "0.2.0-rc.1").unwrap().is_lt());
        assert!(parse_version("abc").is_none());
    }

    #[test]
    fn evaluates_available_flag() {
        let check = evaluate("0.1.0", "v0.2.0", "https://example/releases", "notes");
        assert!(check.available);
        assert_eq!(check.latest, "0.2.0");
        let same = evaluate("0.2.0", "v0.2.0", "", "");
        assert!(!same.available);
        let older = evaluate("0.3.0", "v0.2.0", "", "");
        assert!(!older.available);
    }

    #[test]
    fn parses_release_assets_and_notes() {
        let body = r###"{"tag_name":"v1.3.0","html_url":"https://github.com/x/y/releases/tag/v1.3.0","body":"## 新增\n- A","published_at":"2026-12-20T08:00:00Z","assets":[{"name":"OpenStark-1.3.0-x64.msi","browser_download_url":"https://github.com/x/y/releases/download/v1.3.0/OpenStark-1.3.0-x64.msi"},{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/x/y/releases/download/v1.3.0/SHA256SUMS.txt"}]}"###;
        let release = super::parse_release(body).unwrap();
        assert_eq!(release.tag, "v1.3.0");
        assert_eq!(
            release.asset_url,
            "https://github.com/x/y/releases/download/v1.3.0/OpenStark-1.3.0-x64.msi"
        );
        assert_eq!(release.published_at, "2026-12-20T08:00:00Z");
        assert_eq!(release.notes, "## 新增\n- A");
        let check = super::evaluate_release("1.2.1", &release);
        assert!(check.available);
        assert_eq!(check.download_url, release.asset_url);
    }

    #[test]
    fn parses_gitee_release_and_derives_page_url() {
        let body = r###"{"id":1,"tag_name":"v0.0.5","name":"v0.0.5","body":"## 变更\n- A","created_at":"2026-12-26T16:05:36+08:00","assets":[{"name":"v0.0.5.zip","browser_download_url":"https://gitee.com/PlusLZZ/OpenStark/archive/refs/tags/v0.0.5.zip"},{"name":"SHA256SUMS.txt","browser_download_url":"https://gitee.com/PlusLZZ/OpenStark/releases/download/v0.0.5/SHA256SUMS.txt"},{"name":"OpenStark-0.0.5-x64.msi","browser_download_url":"https://gitee.com/PlusLZZ/OpenStark/releases/download/v0.0.5/OpenStark-0.0.5-x64.msi"}]}"###;
        let release = parse_release(body).unwrap();
        assert_eq!(release.tag, "v0.0.5");
        assert_eq!(
            release.asset_url,
            "https://gitee.com/PlusLZZ/OpenStark/releases/download/v0.0.5/OpenStark-0.0.5-x64.msi"
        );
        assert_eq!(release.published_at, "2026-12-26T16:05:36+08:00");
        assert_eq!(
            release.notes,
            "## 变更
- A"
        );
    }

    #[test]
    fn download_falls_back_and_keeps_partial_cleanup() {
        let dir = std::env::temp_dir().join(format!("openstark-dl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("OpenStark-x64.msi");
        let urls = vec!["https://a/first".to_owned(), "https://b/second".to_owned()];
        let used = super::download_with_fallback_with(&urls, &dest, &|url, path| {
            if url.ends_with("first") {
                std::fs::write(path, b"partial")?;
                anyhow::bail!("连接中断");
            }
            std::fs::write(path, b"complete")?;
            Ok(())
        })
        .unwrap();
        assert_eq!(used, "https://b/second");
        assert_eq!(std::fs::read(&dest).unwrap(), b"complete");
        assert!(!dir.join("OpenStark-x64.msi.part").exists());

        // 全部失败时保留已下载的完整文件
        let err = super::download_with_fallback_with(&urls, &dest, &|_, path| {
            std::fs::write(path, b"broken")?;
            anyhow::bail!("网络失败")
        });
        assert!(err.is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), b"complete");
        assert!(!dir.join("OpenStark-x64.msi.part").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn progress_percent_handles_known_and_unknown_total() {
        assert_eq!(super::progress_percent(0, 100), Some(0));
        assert_eq!(super::progress_percent(50, 100), Some(50));
        assert_eq!(super::progress_percent(100, 100), Some(100));
        assert_eq!(super::progress_percent(150, 100), Some(100));
        assert_eq!(super::progress_percent(10, 0), None);
    }

    #[test]
    fn download_candidates_prefer_gitee_and_keep_github_fallback() {
        let gitee =
            "https://gitee.com/PlusLZZ/OpenStark/releases/download/v0.0.6/OpenStark-0.0.6-x64.msi";
        let github = "https://github.com/liuzz-plus/OpenStark/releases/download/v0.0.6/OpenStark-0.0.6-x64.msi";
        assert_eq!(super::download_candidates(gitee), vec![gitee, github]);
        assert_eq!(
            super::download_candidates(github),
            vec![gitee.to_owned(), github.to_owned()]
        );
        assert!(super::download_candidates("https://example.com/x.msi").len() == 1);
        assert!(super::download_candidates("").is_empty());
    }

    #[test]
    fn check_with_injected_fetcher_caches_state() {
        let dir = std::env::temp_dir().join(format!("openstark-upgrade-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let fetcher = |_url: &str| {
            Ok(
                r#"{"tag_name":"v9.9.9","html_url":"https://github.com/x/y/releases/v9.9.9","body":"release notes"}"#
                    .to_owned(),
            )
        };
        let check = check_with(
            &dir,
            "https://api.github.com/repos/x/y/releases/latest",
            &fetcher,
        )
        .unwrap();
        assert!(check.available);
        assert_eq!(check.latest, "9.9.9");
        let cached = UpgradeState::load(&dir);
        assert_eq!(cached.latest_version, "9.9.9");
        assert!(cached.checked_at > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
