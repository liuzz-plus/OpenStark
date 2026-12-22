//! 预览视图：标签页内 WebView2 嵌入。
//!
//! 负责在 gpui 窗口范围内定位 WebView2 子窗口区域、把 gpui 逻辑 bounds 与 DPI 缩放
//! 同步到 WebView2 控制器，并在标签关闭/切换时销毁 WebView2 实例。

#[cfg(target_os = "windows")]
use std::cell::{Cell, RefCell};
#[cfg(target_os = "windows")]
use std::path::PathBuf;
#[cfg(target_os = "windows")]
use std::rc::Rc;

use gpui::prelude::*;
#[cfg(not(target_os = "windows"))]
use gpui::px;
use gpui::{Bounds, Context, IntoElement, Pixels, Render, Window, canvas, div};

#[cfg(target_os = "windows")]
use {
    openstark_preview::webview2::WebView2Host,
    raw_window_handle::{HasWindowHandle as _, RawWindowHandle},
    windows::Win32::Foundation::HWND,
};

#[cfg(target_os = "windows")]
type SharedBounds = Rc<RefCell<Option<(Bounds<Pixels>, f32)>>>;

/// WebView2 预览宿主视图。
pub struct PreviewView {
    html: String,
    #[cfg(target_os = "windows")]
    user_data_dir: PathBuf,
    #[cfg(target_os = "windows")]
    host: Rc<RefCell<Option<WebView2Host>>>,
    /// 最近一次绘制捕获的逻辑 bounds 与 DPI 缩放。
    #[cfg(target_os = "windows")]
    bounds: SharedBounds,
    /// 是否已开始创建 WebView2。
    #[cfg(target_os = "windows")]
    started: bool,
    /// 当前是否处于激活（显示）状态。
    #[cfg(target_os = "windows")]
    active: Rc<Cell<bool>>,
    #[cfg(target_os = "windows")]
    error: Rc<RefCell<Option<String>>>,
    #[cfg(not(target_os = "windows"))]
    error: Option<String>,
}

impl PreviewView {
    /// 创建预览视图并立即加载 `html`。
    pub fn new(html: impl Into<String>, user_data_dir: impl Into<std::path::PathBuf>) -> Self {
        #[cfg(target_os = "windows")]
        let user_data_dir = user_data_dir.into();
        #[cfg(not(target_os = "windows"))]
        let _ = user_data_dir.into();
        Self {
            html: html.into(),
            #[cfg(target_os = "windows")]
            user_data_dir,
            #[cfg(target_os = "windows")]
            host: Rc::new(RefCell::new(None)),
            #[cfg(target_os = "windows")]
            bounds: Rc::new(RefCell::new(None)),
            #[cfg(target_os = "windows")]
            started: false,
            #[cfg(target_os = "windows")]
            active: Rc::new(Cell::new(true)),
            #[cfg(target_os = "windows")]
            error: Rc::new(RefCell::new(None)),
            #[cfg(not(target_os = "windows"))]
            error: None,
        }
    }

    /// 替换加载的 HTML。
    pub fn set_html(&mut self, html: impl Into<String>, cx: &mut Context<Self>) {
        self.html = html.into();
        #[cfg(target_os = "windows")]
        if let Some(host) = self.host.borrow().as_ref()
            && let Err(err) = host.navigate_to_string(&self.html)
        {
            *self.error.borrow_mut() = Some(err.to_string());
        }
        cx.notify();
    }

    /// 设置 WebView2 是否显示（标签页切换时调用）。
    ///
    /// 未激活时隐藏子窗口，避免遮挡 gpui 绘制的其他标签页内容。
    pub fn set_active(&self, active: bool) {
        #[cfg(target_os = "windows")]
        {
            self.active.set(active);
            if let Some(host) = self.host.borrow().as_ref() {
                host.set_visible(active);
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = active;
    }

    /// 把焦点交给 WebView2。
    pub fn focus_webview(&self) {
        #[cfg(target_os = "windows")]
        if let Some(host) = self.host.borrow().as_ref() {
            host.focus();
        }
    }

    /// 当前加载的 HTML。
    pub fn html(&self) -> &str {
        &self.html
    }

    /// 捕获的错误信息。
    pub fn error(&self) -> Option<String> {
        #[cfg(target_os = "windows")]
        {
            self.error.borrow().clone()
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.error.clone()
        }
    }

    /// WebView2 是否已创建。
    #[cfg(target_os = "windows")]
    pub fn has_host(&self) -> bool {
        self.host.borrow().is_some()
    }
}

impl Drop for PreviewView {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        {
            // 销毁 WebView2 控制器，释放子窗口与运行时占用。
            self.host.borrow_mut().take();
        }
    }
}

impl Render for PreviewView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "windows")]
        {
            if !self.started {
                let hwnd = window
                    .window_handle()
                    .ok()
                    .and_then(|handle| match handle.as_raw() {
                        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
                        _ => None,
                    });
                if let Some(hwnd) = hwnd {
                    self.started = true;
                    let html = self.html.clone();
                    let user_data_dir = self.user_data_dir.clone();
                    let host_slot = self.host.clone();
                    let bounds_slot = self.bounds.clone();
                    let error_slot = self.error.clone();
                    let active_slot = self.active.clone();
                    // 在前台任务中创建 WebView2：初始化内部会泵 Windows 消息，
                    // 不能在 gpui 的借用周期或绘制过程中执行。
                    cx.spawn(async move |this, cx| {
                        let created =
                            WebView2Host::new(HWND(hwnd as *mut core::ffi::c_void), &user_data_dir);
                        match created {
                            Ok(host) => {
                                if let Err(err) = host.navigate_to_string(&html) {
                                    *error_slot.borrow_mut() = Some(err.to_string());
                                }
                                host.set_visible(active_slot.get());
                                *host_slot.borrow_mut() = Some(host);
                                if let Some(host) = host_slot.borrow().as_ref()
                                    && let Some((bounds, scale)) = *bounds_slot.borrow()
                                {
                                    host.sync_bounds(
                                        f32::from(bounds.origin.x),
                                        f32::from(bounds.origin.y),
                                        f32::from(bounds.size.width),
                                        f32::from(bounds.size.height),
                                        scale,
                                    );
                                }
                            }
                            Err(err) => {
                                *error_slot.borrow_mut() = Some(err.to_string());
                            }
                        }
                        let _ = this.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                }
            }

            let host_slot = self.host.clone();
            let bounds_slot = self.bounds.clone();
            div()
                .size_full()
                .child(
                    canvas(
                        move |_, _window, _cx| {},
                        move |bounds, _, window, _cx| {
                            let scale = window.scale_factor();
                            *bounds_slot.borrow_mut() = Some((bounds, scale));
                            if let Some(host) = host_slot.borrow().as_ref() {
                                host.sync_bounds(
                                    f32::from(bounds.origin.x),
                                    f32::from(bounds.origin.y),
                                    f32::from(bounds.size.width),
                                    f32::from(bounds.size.height),
                                    scale,
                                );
                            }
                        },
                    )
                    .size_full(),
                )
                .into_any_element()
        }

        #[cfg(not(target_os = "windows"))]
        {
            let error = self.error.clone();
            let mut root = div().size_full().bg(gpui::black()).p(px(20.)).gap_2();
            if let Some(error) = error {
                root = root
                    .child(format!("WebView2 预览不可用：{error}"))
                    .child("已降级为原生渲染或源码查看");
            } else {
                root = root.child(self.html.clone());
            }
            root.into_any_element()
        }
    }
}

/// 用于阶段 0 手动验证的 HTML 页面构造。
pub fn wrap_preview_html(body: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline';\">\
         <style>body{{margin:0;font-family:'Segoe UI',sans-serif;padding:16px;}}</style>\
         </head><body>{body}</body></html>"
    )
}
