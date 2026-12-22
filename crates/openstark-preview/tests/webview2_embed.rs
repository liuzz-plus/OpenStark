//! WebView2 嵌入验证：在真实 Win32 窗口上创建 WebView2 宿主，
//! 检查用户数据目录、bounds 同步（含 DPI 缩放）、焦点转发与 HTML 导航。
#![cfg(target_os = "windows")]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use openstark_preview::webview2::WebView2Host;
use openstark_preview::{PreviewBackend, detect_backend};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
    RegisterClassW, TranslateMessage, UnregisterClassW, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows::core::w;

unsafe extern "system" fn test_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: 默认窗口过程处理全部未处理消息。
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn pump_messages(duration: Duration) {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        // SAFETY: 在当前线程消息队列上抽取并派发消息。
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn test_user_data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("tmp")
        .join(format!("webview2-embed-{}", std::process::id()))
}

#[test]
fn webview2_embeds_into_win32_window_with_bounds_and_focus() {
    if !matches!(detect_backend(), PreviewBackend::WebView2(_)) {
        eprintln!("跳过：本机未检测到 WebView2 Runtime");
        return;
    }

    // SAFETY: COM STA 初始化用于本测试线程；失败（已初始化）可忽略。
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };

    let class_name = w!("OpenStarkWebView2EmbedTest");
    // SAFETY: 注册并创建隐藏测试窗口，回调为普通 DefWindowProc 包装。
    let hwnd = unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(test_window_proc),
            hInstance: instance,
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            Default::default(),
            class_name,
            w!("openstark-webview2-test"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            800,
            600,
            None,
            None,
            Some(instance),
            None,
        )
        .expect("创建隐藏测试窗口失败")
    };

    let user_data_dir = test_user_data_dir();
    let _ = std::fs::remove_dir_all(&user_data_dir);
    let host = WebView2Host::new(hwnd, &user_data_dir).expect("创建 WebView2 宿主失败");
    assert!(user_data_dir.is_dir(), "用户数据目录应已创建");

    // 逻辑像素 bounds × DPI 缩放
    host.sync_bounds(10.0, 20.0, 300.0, 200.0, 1.0);
    let bounds = host.bounds().expect("读取 bounds 失败");
    assert_eq!(
        (bounds.left, bounds.top, bounds.right, bounds.bottom),
        (10, 20, 310, 220)
    );

    host.sync_bounds(10.0, 20.0, 300.0, 200.0, 1.5);
    let bounds = host.bounds().expect("读取 bounds 失败");
    assert_eq!(
        (bounds.left, bounds.top, bounds.right, bounds.bottom),
        (15, 30, 465, 330)
    );

    host.navigate_to_string(
        "<!doctype html><html><body><h1 id=\"t\">OpenStark WebView2 OK</h1></body></html>",
    )
    .expect("加载内联 HTML 失败");
    pump_messages(Duration::from_millis(300));

    host.focus();
    pump_messages(Duration::from_millis(100));

    drop(host);
    // SAFETY: 窗口在测试末尾销毁并注销窗口类。
    unsafe {
        let _ = DestroyWindow(hwnd);
        let _ = UnregisterClassW(class_name, GetModuleHandleW(None).ok().map(Into::into));
    }
    let _ = std::fs::remove_dir_all(&user_data_dir);
}
