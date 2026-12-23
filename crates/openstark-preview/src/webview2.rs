//! WebView2 子窗口宿主。
//!
//! 在宿主 HWND 内创建 `ICoreWebView2Controller`，负责：
//! - 显式用户数据目录 `<安装目录>/data/cache/webview2`（不写 `%APPDATA%`）
//! - 逻辑 bounds 与 DPI 缩放同步到 WebView2 控制器
//! - 焦点转发（`MoveFocus`）
//! - 关闭时销毁控制器与 WebView2

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;

use anyhow::{Context as _, Result, anyhow};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, CreateCoreWebView2EnvironmentWithOptions,
    ICoreWebView2, ICoreWebView2Controller, ICoreWebView2Controller3, ICoreWebView2Environment,
    ICoreWebView2EnvironmentOptions,
};
use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, NavigationStartingEventHandler,
    WebMessageReceivedEventHandler, wait_with_pump,
};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::PWSTR;
use windows::core::{HSTRING, Interface as _, PCWSTR};
use windows_core::BOOL;

/// WebView2 宿主：控制器、页面对象与显式用户数据目录。
pub struct WebView2Host {
    controller: Rc<ICoreWebView2Controller>,
    webview: Rc<ICoreWebView2>,
    user_data_dir: PathBuf,
    messages: Rc<std::cell::RefCell<Vec<String>>>,
    blocked_navigations: Rc<std::cell::RefCell<Vec<String>>>,
}

impl WebView2Host {
    /// 在 `parent_hwnd` 内创建 WebView2，并把环境用户数据目录固定到 `user_data_dir`。
    ///
    /// 必须在 UI 线程调用（COM 已由 gpui 的 OLE 初始化满足）。
    pub fn new(parent_hwnd: HWND, user_data_dir: impl AsRef<Path>) -> Result<Self> {
        Self::new_with_interception(parent_hwnd, user_data_dir, false)
    }

    /// 创建 WebView2 并可选拦截 http/https 导航（预览页外链改由应用新标签打开）。
    pub fn new_with_interception(
        parent_hwnd: HWND,
        user_data_dir: impl AsRef<Path>,
        intercept_http_navigation: bool,
    ) -> Result<Self> {
        let user_data_dir = user_data_dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&user_data_dir).with_context(|| {
            format!(
                "创建 WebView2 用户数据目录失败: {}",
                user_data_dir.display()
            )
        })?;

        let data_dir_wide = HSTRING::from(
            user_data_dir
                .to_str()
                .ok_or_else(|| anyhow!("用户数据目录不是有效 UTF-8"))?,
        );
        let options = CoreWebView2EnvironmentOptions::default();
        let options_iface = ICoreWebView2EnvironmentOptions::from(options);

        let environment = {
            let (tx, rx) = mpsc::channel();
            let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                move |error_code, environment| {
                    let result: std::result::Result<ICoreWebView2Environment, webview2_com::Error> =
                        (|| {
                            error_code?;
                            environment.ok_or_else(|| webview2_com::Error::from(E_POINTER))
                        })();
                    tx.send(result)
                        .map_err(|_| windows::core::Error::from(E_POINTER))
                },
            ));
            // SAFETY: COM 调用在 UI 线程；回调由 WebView2 的消息泵派发。
            unsafe {
                CreateCoreWebView2EnvironmentWithOptions(
                    PCWSTR::null(),
                    &data_dir_wide,
                    &options_iface,
                    &handler,
                )
                .map_err(|err| anyhow!("创建 WebView2 环境失败: {err}"))?;
            }
            wait_with_pump(rx)??
        };

        let controller = {
            let (tx, rx) = mpsc::channel();
            let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                move |error_code, controller| {
                    let result: std::result::Result<ICoreWebView2Controller, webview2_com::Error> =
                        (|| {
                            error_code?;
                            controller.ok_or_else(|| webview2_com::Error::from(E_POINTER))
                        })();
                    tx.send(result)
                        .map_err(|_| windows::core::Error::from(E_POINTER))
                },
            ));
            // SAFETY: 父窗口由调用方保证有效并在宿主生命周期内存活。
            unsafe {
                environment
                    .CreateCoreWebView2Controller(parent_hwnd, &handler)
                    .map_err(|err| anyhow!("创建 WebView2 控制器失败: {err}"))?;
            }
            wait_with_pump(rx)??
        };
        let controller = Rc::new(controller);
        // SAFETY: 控制器刚创建，CoreWebView2 可用。
        let webview = Rc::new(unsafe {
            controller
                .CoreWebView2()
                .map_err(|err| anyhow!("获取 CoreWebView2 失败: {err}"))?
        });

        // SAFETY: 控制器、页面均可用。
        unsafe {
            if let Ok(settings) = webview.Settings() {
                let _ = settings.SetIsStatusBarEnabled(false);
                let _ = settings.SetAreDefaultContextMenusEnabled(true);
                let _ = settings.SetAreDevToolsEnabled(true);
            }
            let _ = controller.SetIsVisible(true);
        }

        let messages: Rc<std::cell::RefCell<Vec<String>>> =
            Rc::new(std::cell::RefCell::new(Vec::new()));
        let inbox = messages.clone();
        // SAFETY: 事件处理器在 UI 线程回调；收到的消息暂存在 Shared 列表由上层排空。
        unsafe {
            let mut token = 0;
            let _ = webview.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_webview, args| {
                    if let Some(args) = args {
                        let mut raw = PWSTR::null();
                        if args.WebMessageAsJson(&mut raw).is_ok() && !raw.is_null() {
                            if let Ok(text) = raw.to_string() {
                                inbox.borrow_mut().push(text);
                            }
                            CoTaskMemFree(Some(raw.as_ptr().cast()));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            );
        }

        let blocked_navigations: Rc<std::cell::RefCell<Vec<String>>> =
            Rc::new(std::cell::RefCell::new(Vec::new()));
        if intercept_http_navigation {
            let blocked = blocked_navigations.clone();
            // SAFETY: 事件处理器在 UI 线程回调；外部链接先记录再取消导航。
            unsafe {
                let mut token = 0;
                let _ = webview.add_NavigationStarting(
                    &NavigationStartingEventHandler::create(Box::new(move |_webview, args| {
                        if let Some(args) = args {
                            let mut raw = PWSTR::null();
                            if args.Uri(&mut raw).is_ok() && !raw.is_null() {
                                let uri = raw.to_string().unwrap_or_default();
                                let is_preview_host =
                                    uri.contains(&format!("://{}/", crate::markdown::ASSET_HOST));
                                if !is_preview_host
                                    && (uri.starts_with("http://") || uri.starts_with("https://"))
                                {
                                    blocked.borrow_mut().push(uri);
                                    let _ = args.SetCancel(true);
                                }
                                CoTaskMemFree(Some(raw.as_ptr().cast()));
                            }
                        }
                        Ok(())
                    })),
                    &mut token,
                );
            }
        }

        Ok(Self {
            controller,
            webview,
            user_data_dir,
            messages,
            blocked_navigations,
        })
    }

    /// 取走被拦截的外部导航地址。
    pub fn take_blocked_navigations(&self) -> Vec<String> {
        self.blocked_navigations.borrow_mut().drain(..).collect()
    }

    /// 执行页面脚本（`ExecuteScript`），忽略完成回调。
    pub fn execute_script(&self, script: &str) -> Result<()> {
        let script = HSTRING::from(script);
        // SAFETY: 页面在 UI 线程创建。
        unsafe {
            self.webview
                .ExecuteScript(
                    &script,
                    &webview2_com::ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))),
                )
                .map_err(|err| anyhow!("执行脚本失败: {err}"))
        }
    }

    /// 取走页面通过 `window.chrome.webview.postMessage` 发来的消息。
    pub fn take_messages(&self) -> Vec<String> {
        std::mem::take(&mut *self.messages.borrow_mut())
    }

    /// 把主机名映射到本地资源目录（`SetVirtualHostNameToFolderMapping`，`https` 访问）。
    pub fn map_virtual_host(&self, host: &str, folder: &Path) -> Result<()> {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
        let host = HSTRING::from(host);
        let folder = HSTRING::from(
            folder
                .to_str()
                .ok_or_else(|| anyhow!("资源目录不是有效 UTF-8"))?,
        );
        // SAFETY: 页面在 UI 线程创建；文件夹在映射期间保持存在。
        unsafe {
            let webview3 = self
                .webview
                .cast::<ICoreWebView2_3>()
                .map_err(|err| anyhow!("WebView2 版本不支持虚拟主机映射: {err}"))?;
            webview3
                .SetVirtualHostNameToFolderMapping(
                    &host,
                    &folder,
                    webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
                )
                .map_err(|err| anyhow!("设置虚拟主机映射失败: {err}"))
        }
    }

    /// 导航到 URL（`Navigate`，须先调用 [`Self::map_virtual_host`]）。
    pub fn navigate(&self, url: &str) -> Result<()> {
        let url = HSTRING::from(url);
        // SAFETY: 页面在 UI 线程创建。
        unsafe {
            self.webview
                .Navigate(&url)
                .map_err(|err| anyhow!("导航失败: {err}"))
        }
    }

    /// 展示内联 HTML（`NavigateToString`）。
    pub fn navigate_to_string(&self, html: &str) -> Result<()> {
        let html = HSTRING::from(html);
        // SAFETY: 页面在 UI 线程创建。
        unsafe {
            self.webview
                .NavigateToString(&html)
                .map_err(|err| anyhow!("加载 HTML 失败: {err}"))
        }
    }

    /// 按逻辑坐标与缩放因子同步 WebView2 的 bounds。
    ///
    /// `left`/`top` 为相对宿主客户区的逻辑像素（与 gpui bounds 一致），
    /// `scale_factor` 取宿主窗口 DPI 缩放。
    pub fn sync_bounds(&self, left: f32, top: f32, width: f32, height: f32, scale_factor: f32) {
        let rect = RECT {
            left: (left * scale_factor).round() as i32,
            top: (top * scale_factor).round() as i32,
            right: ((left + width) * scale_factor).round() as i32,
            bottom: ((top + height) * scale_factor).round() as i32,
        };
        // SAFETY: UI 线程调用；RECT 为物理像素。
        unsafe {
            let _ = self.controller.SetBounds(rect);
            if let Ok(controller3) = self.controller.cast::<ICoreWebView2Controller3>() {
                let _ = controller3.SetRasterizationScale(f64::from(scale_factor));
            }
        }
    }

    /// 显示/隐藏 WebView2 子窗口（标签页切换时隐藏，避免遮挡 gpui 内容）。
    pub fn set_visible(&self, visible: bool) {
        // SAFETY: UI 线程调用。
        unsafe {
            let _ = self.controller.SetIsVisible(visible);
        }
    }

    /// 后退到上一页。
    pub fn go_back(&self) -> Result<()> {
        // SAFETY: UI 线程调用。
        unsafe {
            self.webview
                .GoBack()
                .map_err(|err| anyhow!("后退失败: {err}"))
        }
    }

    /// 前进到下一页。
    pub fn go_forward(&self) -> Result<()> {
        // SAFETY: UI 线程调用。
        unsafe {
            self.webview
                .GoForward()
                .map_err(|err| anyhow!("前进失败: {err}"))
        }
    }

    /// 重新加载当前页面。
    pub fn reload(&self) -> Result<()> {
        // SAFETY: UI 线程调用。
        unsafe {
            self.webview
                .Reload()
                .map_err(|err| anyhow!("刷新失败: {err}"))
        }
    }

    /// 打开 WebView2 开发人员工具窗口。
    pub fn open_devtools(&self) -> Result<()> {
        // SAFETY: UI 线程调用。
        unsafe {
            self.webview
                .OpenDevToolsWindow()
                .map_err(|err| anyhow!("打开开发人员工具失败: {err}"))
        }
    }

    /// 是否可以后退。
    pub fn can_go_back(&self) -> bool {
        let mut value = BOOL::from(false);
        // SAFETY: UI 线程调用。
        unsafe { self.webview.CanGoBack(&mut value).is_ok() && value.as_bool() }
    }

    /// 是否可以前进。
    pub fn can_go_forward(&self) -> bool {
        let mut value = BOOL::from(false);
        // SAFETY: UI 线程调用。
        unsafe { self.webview.CanGoForward(&mut value).is_ok() && value.as_bool() }
    }

    /// 把键盘焦点交给 WebView2。
    pub fn focus(&self) {
        // SAFETY: UI 线程调用。
        unsafe {
            let _ = self
                .controller
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }

    /// 当前用户数据目录。
    pub fn user_data_dir(&self) -> &Path {
        &self.user_data_dir
    }

    /// 当前控制器 bounds（物理像素）。
    pub fn bounds(&self) -> Result<RECT> {
        let mut rect = RECT::default();
        // SAFETY: UI 线程调用。
        unsafe { self.controller.Bounds(&mut rect) }
            .map_err(|err| anyhow!("读取 WebView2 bounds 失败: {err}"))?;
        Ok(rect)
    }

    /// 控制器引用。
    pub fn controller(&self) -> &ICoreWebView2Controller {
        &self.controller
    }

    /// 页面对象引用。
    pub fn webview(&self) -> &ICoreWebView2 {
        &self.webview
    }
}

impl Drop for WebView2Host {
    fn drop(&mut self) {
        // SAFETY: 关闭控制器即销毁子窗口与 WebView2 占用。
        unsafe {
            let _ = self.controller.Close();
        }
    }
}
