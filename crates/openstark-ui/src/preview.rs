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
    /// WebView2 不可用时的原生降级文本。
    fallback: String,
    #[cfg(target_os = "windows")]
    user_data_dir: PathBuf,
    /// 预览资源目录（KaTeX / Mermaid），映射为虚拟主机。
    #[cfg(target_os = "windows")]
    asset_dir: PathBuf,
    #[cfg(target_os = "windows")]
    host: Rc<RefCell<Option<WebView2Host>>>,
    /// 最近一次绘制捕获的逻辑 bounds 与 DPI 缩放。
    #[cfg(target_os = "windows")]
    bounds: SharedBounds,
    /// 是否已开始创建 WebView2。
    #[cfg(target_os = "windows")]
    started: bool,
    /// 页面尚未创建时是否已完成加载。
    #[cfg(target_os = "windows")]
    pending_scroll: Rc<Cell<Option<f32>>>,
    #[cfg(target_os = "windows")]
    pending_dark: Rc<Cell<Option<bool>>>,
    /// 页面报告的滚动指标：(scrollTop, scrollHeight, clientHeight)。
    #[cfg(target_os = "windows")]
    scroll_metrics: Rc<RefCell<Option<(f32, f32, f32)>>>,
    /// 页面点击的 wikilink 目标累计。
    #[cfg(target_os = "windows")]
    wikilinks: Rc<RefCell<Vec<String>>>,
    /// 页面点击的外部链接累计。
    #[cfg(target_os = "windows")]
    external_urls: Rc<RefCell<Vec<String>>>,
    /// 是否为外部浏览器标签（页面直接导航，不写预览页）。
    #[cfg(target_os = "windows")]
    browser_url: Rc<RefCell<Option<String>>>,
    /// 是否拦截 http/https 导航（预览页外链新标签打开）。
    #[cfg(target_os = "windows")]
    intercept_external: bool,
    /// 当前是否处于激活（显示）状态。
    #[cfg(target_os = "windows")]
    active: Rc<Cell<bool>>,
    #[cfg(target_os = "windows")]
    error: Rc<RefCell<Option<String>>>,
    /// 第二级降级：系统 Edge/Chrome 的 `--app` 窗口进程。
    #[cfg(target_os = "windows")]
    browser_child: Rc<RefCell<Option<std::process::Child>>>,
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
        #[cfg(target_os = "windows")]
        let asset_dir = user_data_dir
            .parent()
            .map(|cache| cache.join("preview"))
            .unwrap_or_else(|| PathBuf::from("preview-assets"));
        Self {
            html: html.into(),
            fallback: String::new(),
            #[cfg(target_os = "windows")]
            user_data_dir,
            #[cfg(target_os = "windows")]
            asset_dir,
            #[cfg(target_os = "windows")]
            host: Rc::new(RefCell::new(None)),
            #[cfg(target_os = "windows")]
            bounds: Rc::new(RefCell::new(None)),
            #[cfg(target_os = "windows")]
            started: false,
            #[cfg(target_os = "windows")]
            pending_scroll: Rc::new(Cell::new(None)),
            #[cfg(target_os = "windows")]
            pending_dark: Rc::new(Cell::new(None)),
            #[cfg(target_os = "windows")]
            scroll_metrics: Rc::new(RefCell::new(None)),
            #[cfg(target_os = "windows")]
            wikilinks: Rc::new(RefCell::new(Vec::new())),
            #[cfg(target_os = "windows")]
            external_urls: Rc::new(RefCell::new(Vec::new())),
            #[cfg(target_os = "windows")]
            browser_url: Rc::new(RefCell::new(None)),
            #[cfg(target_os = "windows")]
            intercept_external: true,
            #[cfg(target_os = "windows")]
            active: Rc::new(Cell::new(true)),
            #[cfg(target_os = "windows")]
            error: Rc::new(RefCell::new(None)),
            #[cfg(target_os = "windows")]
            browser_child: Rc::new(RefCell::new(None)),
            #[cfg(not(target_os = "windows"))]
            error: None,
        }
    }

    /// 创建外部浏览器视图：直接导航到 `url`，不映射预览资源。
    pub fn new_browser(
        url: impl Into<String>,
        user_data_dir: impl Into<std::path::PathBuf>,
    ) -> Self {
        let mut view = Self::new(String::new(), user_data_dir);
        let url = url.into();
        #[cfg(target_os = "windows")]
        {
            *view.browser_url.borrow_mut() = Some(url);
            view.intercept_external = false;
        }
        #[cfg(not(target_os = "windows"))]
        {
            view.html = url;
        }
        view
    }

    /// 导航到新地址（外部浏览器视图使用）。
    pub fn navigate_url(&mut self, url: &str) {
        #[cfg(target_os = "windows")]
        {
            *self.browser_url.borrow_mut() = Some(url.to_owned());
            if let Some(host) = self.host.borrow().as_ref() {
                let _ = host.navigate(url);
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.html = url.to_owned();
        }
    }

    /// 后退。
    pub fn go_back(&self) {
        #[cfg(target_os = "windows")]
        if let Some(host) = self.host.borrow().as_ref() {
            let _ = host.go_back();
        }
    }

    /// 前进。
    pub fn go_forward(&self) {
        #[cfg(target_os = "windows")]
        if let Some(host) = self.host.borrow().as_ref() {
            let _ = host.go_forward();
        }
    }

    /// 刷新。
    pub fn reload(&self) {
        #[cfg(target_os = "windows")]
        if let Some(host) = self.host.borrow().as_ref() {
            let _ = host.reload();
        }
    }

    /// 打开开发人员工具。
    pub fn open_devtools(&self) {
        #[cfg(target_os = "windows")]
        if let Some(host) = self.host.borrow().as_ref() {
            let _ = host.open_devtools();
        }
    }

    /// 当前导航地址（浏览器视图）。
    pub fn current_url(&self) -> String {
        #[cfg(target_os = "windows")]
        {
            self.browser_url.borrow().clone().unwrap_or_default()
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.html.clone()
        }
    }

    /// 替换加载的 HTML。
    pub fn set_html(&mut self, html: impl Into<String>, cx: &mut Context<Self>) {
        self.html = html.into();
        #[cfg(target_os = "windows")]
        if self.browser_url.borrow().is_some() {
            cx.notify();
            return;
        }
        #[cfg(target_os = "windows")]
        if let Some(host) = self.host.borrow().as_ref() {
            if let Err(err) = openstark_preview::markdown::write_page(&self.asset_dir, &self.html) {
                *self.error.borrow_mut() = Some(format!("写入预览页面失败: {err}"));
            } else if let Err(err) = host.navigate(&openstark_preview::markdown::page_url()) {
                *self.error.borrow_mut() = Some(err.to_string());
            }
        }
        cx.notify();
    }

    /// 当前是否处于显示状态。
    pub fn is_active(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            self.active.get()
        }
        #[cfg(not(target_os = "windows"))]
        {
            true
        }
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

    /// 设置 WebView2 不可用时的原生降级文本。
    pub fn set_fallback(&mut self, text: impl Into<String>) {
        self.fallback = text.into();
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

    /// 设置页面主题（深浅）。
    pub fn set_dark(&self, dark: bool) {
        #[cfg(target_os = "windows")]
        {
            self.pending_dark.set(Some(dark));
            if let Some(host) = self.host.borrow().as_ref() {
                let script = format!(
                    "window.postMessage({{type:'setTheme',dark:{}}}, '*');",
                    if dark { "true" } else { "false" }
                );
                let _ = host.execute_script(&script);
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = dark;
    }

    /// 把预览页滚动到指定纵向位置（逻辑像素）。
    pub fn scroll_to(&self, y: f32) {
        #[cfg(target_os = "windows")]
        {
            self.pending_scroll.set(Some(y.max(0.)));
            if let Some(host) = self.host.borrow().as_ref() {
                let script = format!(
                    "window.postMessage({{type:'scrollTo',y:{}}}, '*');",
                    y.max(0.).round()
                );
                let _ = host.execute_script(&script);
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = y;
    }

    /// 排空页面通过 `window.chrome.webview.postMessage` 发来的消息 JSON。
    pub fn take_page_messages(&self) -> Vec<String> {
        #[cfg(target_os = "windows")]
        {
            let messages = self
                .host
                .borrow()
                .as_ref()
                .map(|host| host.take_messages())
                .unwrap_or_default();
            for message in &messages {
                let parsed = serde_json::from_str::<serde_json::Value>(message).ok();
                let value = match parsed {
                    Some(serde_json::Value::String(inner)) => {
                        serde_json::from_str::<serde_json::Value>(&inner).ok()
                    }
                    other => other,
                };
                if let Some(value) = value
                    && let Some(kind) = value.get("type").and_then(|t| t.as_str())
                {
                    if kind == "wikilink" {
                        if let Some(target) = value.get("target").and_then(|t| t.as_str())
                            && !target.trim().is_empty()
                        {
                            self.wikilinks.borrow_mut().push(target.to_owned());
                        }
                        continue;
                    }
                    if kind == "openUrl" {
                        if let Some(url) = value.get("url").and_then(|t| t.as_str())
                            && !url.trim().is_empty()
                        {
                            self.external_urls.borrow_mut().push(url.to_owned());
                        }
                        continue;
                    }
                    let scroll_top = value
                        .get("scrollTop")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.) as f32;
                    let scroll_height = value
                        .get("scrollHeight")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.) as f32;
                    let client_height = value
                        .get("clientHeight")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.) as f32;
                    if scroll_height > 0. {
                        *self.scroll_metrics.borrow_mut() =
                            Some((scroll_top, scroll_height, client_height));
                    }
                }
            }
            messages
        }
        #[cfg(not(target_os = "windows"))]
        {
            Vec::new()
        }
    }

    /// 取走页面自上次轮询后的滚动位置（scrollTop, scrollHeight, clientHeight），
    /// 用于把预览页滚动反向同步到编辑器。
    pub fn take_scroll_report(&self) -> Option<(f32, f32, f32)> {
        #[cfg(target_os = "windows")]
        {
            self.take_page_messages();
            self.scroll_metrics.borrow_mut().take()
        }
        #[cfg(not(target_os = "windows"))]
        {
            None
        }
    }

    /// 取走页面点击的 wikilink 目标列表（不区分大小写/显示文本已在 HTML 中处理）。
    pub fn take_wikilink_targets(&self) -> Vec<String> {
        #[cfg(target_os = "windows")]
        {
            self.take_page_messages();
            let targets: Vec<String> = self.wikilinks.borrow_mut().drain(..).collect();
            targets
        }
        #[cfg(not(target_os = "windows"))]
        {
            Vec::new()
        }
    }

    /// 取走页面点击的外部链接列表。
    pub fn take_external_urls(&self) -> Vec<String> {
        #[cfg(target_os = "windows")]
        {
            self.take_page_messages();
            let mut urls: Vec<String> = self.external_urls.borrow_mut().drain(..).collect();
            if let Some(host) = self.host.borrow().as_ref() {
                urls.extend(host.take_blocked_navigations());
            }
            urls
        }
        #[cfg(not(target_os = "windows"))]
        {
            Vec::new()
        }
    }

    /// 页面最近一次报告的滚动高度（逻辑像素）；未知时为 0。
    pub fn scroll_height(&self) -> f32 {
        #[cfg(target_os = "windows")]
        {
            self.scroll_metrics
                .borrow()
                .map(|(_, height, _)| height)
                .unwrap_or(0.)
        }
        #[cfg(not(target_os = "windows"))]
        {
            0.
        }
    }
}

impl Drop for PreviewView {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        {
            // 销毁 WebView2 控制器，释放子窗口与运行时占用。
            self.host.borrow_mut().take();
            if let Some(mut child) = self.browser_child.borrow_mut().take() {
                let _ = child.kill();
                let _ = child.wait();
            }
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
                    let asset_dir = self.asset_dir.clone();
                    let pending_scroll = self.pending_scroll.clone();
                    let pending_dark = self.pending_dark.clone();
                    let browser_child_slot = self.browser_child.clone();
                    let browser_url_slot = self.browser_url.clone();
                    let intercept_external = self.intercept_external;
                    // 在前台任务中创建 WebView2：初始化内部会泵 Windows 消息，
                    // 不能在 gpui 的借用周期或绘制过程中执行。
                    cx.spawn(async move |this, cx| {
                        let created = WebView2Host::new_with_interception(
                            HWND(hwnd as *mut core::ffi::c_void),
                            &user_data_dir,
                            intercept_external,
                        );
                        match created {
                            Ok(host) => {
                                let browser_url = browser_url_slot.borrow().clone();
                                if let Some(url) = browser_url {
                                    if let Err(err) = host.navigate(&url) {
                                        *error_slot.borrow_mut() = Some(err.to_string());
                                    }
                                } else if let Err(err) =
                                    openstark_preview::markdown::ensure_assets(&asset_dir)
                                {
                                    *error_slot.borrow_mut() =
                                        Some(format!("写入预览资源失败: {err}"));
                                } else if let Err(err) =
                                    openstark_preview::markdown::write_page(&asset_dir, &html)
                                {
                                    *error_slot.borrow_mut() =
                                        Some(format!("写入预览页面失败: {err}"));
                                } else if let Err(err) = host.map_virtual_host(
                                    openstark_preview::markdown::ASSET_HOST,
                                    &asset_dir,
                                ) {
                                    *error_slot.borrow_mut() = Some(err.to_string());
                                } else if let Err(err) =
                                    host.navigate(&openstark_preview::markdown::page_url())
                                {
                                    *error_slot.borrow_mut() = Some(err.to_string());
                                }
                                if let Some(dark) = pending_dark.get() {
                                    let script = format!(
                                        "window.postMessage({{type:'setTheme',dark:{}}}, '*');",
                                        if dark { "true" } else { "false" }
                                    );
                                    let _ = host.execute_script(&script);
                                }
                                if let Some(y) = pending_scroll.get() {
                                    let script = format!(
                                        "window.postMessage({{type:'scrollTo',y:{}}}, '*');",
                                        y.round()
                                    );
                                    let _ = host.execute_script(&script);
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
                                // 第二级降级：系统 Edge/Chrome 的 --app 窗口
                                let mut opened = false;
                                if let openstark_preview::PreviewBackend::BrowserApp(executable) =
                                    openstark_preview::detect_backend()
                                {
                                    let _ = openstark_preview::markdown::ensure_assets(&asset_dir);
                                    if let Ok(page_path) =
                                        openstark_preview::markdown::write_page(&asset_dir, &html)
                                    {
                                        let profile_dir = asset_dir
                                            .parent()
                                            .map(|cache| cache.join("browser-app"))
                                            .unwrap_or_else(|| asset_dir.join("browser-app"));
                                        if let Ok(child) = openstark_preview::launch_browser_app(
                                            &executable,
                                            &page_path,
                                            &profile_dir,
                                            1000,
                                            700,
                                        ) {
                                            *browser_child_slot.borrow_mut() = Some(child);
                                            opened = true;
                                        }
                                    }
                                }
                                *error_slot.borrow_mut() = Some(if opened {
                                    format!("{err}；已用系统浏览器窗口打开预览")
                                } else {
                                    err.to_string()
                                });
                            }
                        }
                        let _ = this.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                }
            }

            // 首次创建后同步当前 bounds（防止 bounds 捕获晚于同步时机）
            if let Some(host) = self.host.borrow().as_ref()
                && let Some((bounds, scale)) = *self.bounds.borrow()
                && f32::from(bounds.size.width) > 0.
            {
                host.sync_bounds(
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.y),
                    f32::from(bounds.size.width),
                    f32::from(bounds.size.height),
                    scale,
                );
            }
            let error = self.error.borrow().clone();
            if let Some(error) = error {
                let mut fallback = div()
                    .size_full()
                    .bg(gpui::rgb(0x1c1c1e))
                    .text_color(gpui::rgb(0xe5e5ea))
                    .p(gpui::px(16.))
                    .child(format!("WebView2 预览不可用：{error}"))
                    .child("已降级为原生渲染");
                if !self.fallback.is_empty() {
                    fallback = fallback.child(
                        div()
                            .mt_2()
                            .text_size(gpui::px(13.))
                            .child(self.fallback.clone()),
                    );
                }
                return fallback.into_any_element();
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
