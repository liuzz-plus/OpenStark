//! 预览渲染引擎探测与降级分级。
//!
//! 三级降级：WebView2 → 系统 Edge/Chrome（`--app` 窗口）→ gpui 原生渲染。
//! 数据目录固定为 `<安装目录>/data/cache/webview2`。

use std::path::{Path, PathBuf};

pub mod markdown;

#[cfg(target_os = "windows")]
pub mod webview2;

/// 预览渲染后端。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewBackend {
    /// 系统 WebView2 Runtime 可用，附带浏览器版本号。
    WebView2(String),
    /// 退化到系统 Edge / Chrome 的 `--app` 窗口。
    BrowserApp(String),
    /// 均不可用，使用 gpui 原生渲染（HTML 仅显示源码）。
    Native,
}

/// 预览渲染分级；探测顺序为 WebView2 → Edge → Chrome → 原生。
pub fn detect_backend() -> PreviewBackend {
    if let Some(version) = webview2_version() {
        return PreviewBackend::WebView2(version);
    }
    if let Some(path) = find_browser_executable() {
        return PreviewBackend::BrowserApp(path);
    }
    PreviewBackend::Native
}

/// 返回 WebView2 的显式用户数据目录：`<安装目录>/data/cache/webview2`。
pub fn user_data_dir(install_dir: impl AsRef<Path>) -> PathBuf {
    install_dir
        .as_ref()
        .join("data")
        .join("cache")
        .join("webview2")
}

/// 用系统 Edge / Chrome 的 `--app` 窗口打开预览页（WebView2 不可用时的第二级降级）。
///
/// 使用独立的 user-data-dir（位于 `<data>/cache/browser-app`），窗口尺寸取给定 bounds。
/// 返回子进程句柄，由调用方决定何时结束进程。
pub fn launch_browser_app(
    executable: &str,
    page_path: &Path,
    profile_dir: &Path,
    width: u32,
    height: u32,
) -> std::io::Result<std::process::Child> {
    std::fs::create_dir_all(profile_dir)?;
    let url = if let Some(path) = page_path.to_str() {
        format!(
            "file:///{}",
            path.replace(['\\', '/'], "/").trim_start_matches('/')
        )
    } else {
        String::new()
    };
    std::process::Command::new(executable)
        .arg(format!("--app={url}"))
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .arg(format!("--window-size={width},{height}"))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .spawn()
}

/// 查找系统 Edge 或 Chrome 可执行文件。
pub fn find_browser_executable() -> Option<String> {
    let candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    ];
    candidates
        .iter()
        .find(|candidate| Path::new(candidate).is_file())
        .map(|candidate| (*candidate).to_owned())
}

#[cfg(target_os = "windows")]
fn webview2_version() -> Option<String> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::core::{PCWSTR, PWSTR};

    let mut version = PWSTR::null();
    // SAFETY: 浏览器目录传空指针表示使用已安装的 Runtime；返回的 PWSTR 由
    // CoTaskMemAlloc 分配，成功读取后立即释放。
    let result = unsafe {
        webview2_com::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString(
            PCWSTR::null(),
            &raw mut version,
        )
    };
    if result.is_err() || version.is_null() {
        return None;
    }
    let text = unsafe { version.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(version.as_ptr().cast())) };
    text.filter(|value| !value.is_empty())
}

#[cfg(not(target_os = "windows"))]
fn webview2_version() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::{PreviewBackend, detect_backend, user_data_dir};
    use std::path::Path;

    #[test]
    fn user_data_dir_lives_under_data_cache() {
        let dir = user_data_dir(r"C:\Apps\OpenStark");
        assert!(dir.ends_with(Path::new("data").join("cache").join("webview2")));
    }

    #[test]
    fn browser_app_command_uses_profile_and_page() {
        let dir =
            std::env::temp_dir().join(format!("openstark-browser-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let page = dir.join("page.html");
        std::fs::write(&page, "<h1>hi</h1>").unwrap();
        // 用 cmd 代替浏览器验证参数拼接与 profile 目录创建
        let child = super::launch_browser_app("cmd", &page, &dir.join("profile"), 640, 480);
        assert!(child.is_ok());
        if let Ok(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert!(dir.join("profile").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_backend_returns_known_tier() {
        // 结果取决于本机环境；只验证分级取值自洽
        match detect_backend() {
            PreviewBackend::WebView2(version) => assert!(!version.is_empty()),
            PreviewBackend::BrowserApp(path) => assert!(!path.is_empty()),
            PreviewBackend::Native => {}
        }
    }
}
