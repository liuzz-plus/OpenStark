//! 阶段 0 手动验证窗口：
//! - 编辑器：10 万行大文件滚动（行级虚拟化）与中文 IME 输入
//! - 终端：ConPTY 启动 PowerShell，alacritty_terminal 解析后 gpui 自绘
//! - 预览：WebView2 嵌入 gpui 窗口（子窗口、bounds/DPI 同步）
//!
//! 运行：`cargo run -p openstark-app --example phase0_verify`

use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Entity, QuitMode, Render, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, px, size,
};
use gpui_component::input::EditorState;
use gpui_component::{Root, Theme, ThemeMode};
use openstark_ui::editor::{EditorView, synthetic_large_file};
use openstark_ui::preview::{PreviewView, wrap_preview_html};
use openstark_ui::terminal::TerminalView;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Editor,
    Terminal,
    Preview,
}

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Tab::Editor => "编辑器（10 万行 + IME）",
            Tab::Terminal => "终端（ConPTY）",
            Tab::Preview => "WebView2 预览",
        }
    }
}

struct VerifyApp {
    tab: Tab,
    editor: Entity<EditorView>,
    terminal: Entity<TerminalView>,
    preview: Entity<PreviewView>,
}

impl VerifyApp {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("plaintext")
                .default_value(synthetic_large_file(100_000))
        });
        state.update(cx, |state, cx| state.focus(window, cx));
        let editor = cx.new(|_| EditorView::new(state));
        let terminal = cx.new(|cx| {
            let view = TerminalView::new(120, 30);
            view.spawn_refresh(cx);
            view
        });
        let html = wrap_preview_html(
            "<h1 style=\"color:#0a84ff\">OpenStark WebView2 嵌入验证</h1>\
             <p>这是通过 <code>ICoreWebView2Controller</code> 嵌入 gpui 窗口的子窗口内容。</p>\
             <p><input placeholder=\"点击这里测试焦点转发\" style=\"padding:6px 10px;width:260px\"></p>\
             <p style=\"color:#30d158\">CSS / HTML 渲染正常</p>",
        );
        let preview = cx.new(|_| PreviewView::new(html, webview_user_data_dir()));
        Self {
            tab: Tab::Editor,
            editor,
            terminal,
            preview,
        }
    }

    fn tab_button(&self, tab: Tab, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.tab == tab;
        div()
            .id(("verify-tab", tab as usize))
            .px(px(12.))
            .py(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_color(if active {
                gpui::white()
            } else {
                gpui::rgb(0xc7c7cc).into()
            })
            .when(active, |this| this.bg(gpui::rgb(0x2c2c2e)))
            .hover(|style| style.bg(gpui::rgb(0x3a3a3c)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.tab = tab;
                if tab == Tab::Editor {
                    let state = this.editor.read(cx).state().clone();
                    state.update(cx, |state, cx| state.focus(window, cx));
                } else {
                    cx.notify();
                }
                this.preview
                    .update(cx, |preview, _| preview.set_active(tab == Tab::Preview));
            }))
            .child(tab.title())
    }

    fn scroll_editor_to(&mut self, fraction: f64, cx: &mut Context<Self>) {
        let state = self.editor.read(cx).state().clone();
        state.update(cx, |state, cx| {
            let height = state.content_height_f64();
            let y = if fraction <= 0.0 {
                0.0
            } else {
                -(height * fraction)
            };
            state.set_scroll_y_f64(y, cx);
        });
    }
}

fn webview_user_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("OPENSTARK_DATA_DIR") {
        return PathBuf::from(dir).join("cache").join("webview2");
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("data")))
        .unwrap_or_else(|| PathBuf::from("data"))
        .join("cache")
        .join("webview2")
}

impl Render for VerifyApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut bar = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(44.))
            .px(px(16.))
            .flex_shrink_0()
            .bg(gpui::rgb(0x1c1c1e))
            .border_b_1()
            .border_color(gpui::rgb(0x3a3a3c));
        for tab in [Tab::Editor, Tab::Terminal, Tab::Preview] {
            bar = bar.child(self.tab_button(tab, cx));
        }
        if self.tab == Tab::Editor {
            bar = bar
                .child(div().flex_1())
                .child(
                    div()
                        .id("verify-scroll-top")
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(gpui::rgb(0x2c2c2e))
                        .on_click(cx.listener(|this, _, _, cx| this.scroll_editor_to(0.0, cx)))
                        .child("顶部"),
                )
                .child(
                    div()
                        .id("verify-scroll-mid")
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(gpui::rgb(0x2c2c2e))
                        .on_click(cx.listener(|this, _, _, cx| this.scroll_editor_to(0.5, cx)))
                        .child("中部"),
                )
                .child(
                    div()
                        .id("verify-scroll-bottom")
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(gpui::rgb(0x2c2c2e))
                        .on_click(cx.listener(|this, _, _, cx| this.scroll_editor_to(1.0, cx)))
                        .child("底部"),
                );
        }

        let content: gpui::AnyElement = match self.tab {
            Tab::Editor => div()
                .size_full()
                .bg(gpui::rgb(0x0b0b0d))
                .child(self.editor.clone())
                .into_any_element(),
            Tab::Terminal => div()
                .size_full()
                .bg(gpui::rgb(0x0b0b0d))
                .child(self.terminal.clone())
                .into_any_element(),
            Tab::Preview => div()
                .size_full()
                .child(self.preview.clone())
                .into_any_element(),
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(gpui::rgb(0x0b0b0d))
            .text_color(gpui::white())
            .child(bar)
            .child(div().flex_1().min_h(px(0.)).child(content))
    }
}

fn main() {
    gpui_platform::application()
        .with_assets(openstark_ui::assets::OpenStarkAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            gpui_component::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);

            let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("OpenStark 阶段 0 验证".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                app_owns_titlebar_drag: true,
                ..Default::default()
            };
            cx.open_window(options, |window, cx| {
                let app = cx.new(|cx| VerifyApp::new(window, cx));
                cx.new(|cx| Root::new(app, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
