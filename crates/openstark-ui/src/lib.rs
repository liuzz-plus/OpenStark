//! OpenStark 界面层：自定义窗口外壳。
//!
//! 窗口骨架与 `docs/交互设计.md` 一致：沉浸式无标题栏，标签栏即顶栏；
//! 左侧 60px 应用工具栏 + 248px 侧栏 + 主区（标签栏 / 面包屑 / 编辑区 / 状态栏）。

pub mod editor;
pub mod preview;
pub mod terminal;
pub mod theme;

use gpui::prelude::*;
use gpui::{
    Context, Div, FocusHandle, FontWeight, KeyDownEvent, Render, Stateful, Window,
    WindowControlArea, div, px,
};
use gpui_component::{Icon, Sizable, h_flex};
use gpui_kit_assets::IconName;

use crate::theme::Palette;

/// 应用外壳视图。
pub struct AppShell {
    dark: bool,
    tabs: Vec<&'static str>,
    active: &'static str,
    panel: Panel,
    side_open: bool,
    focus_mode: bool,
    focus_handle: FocusHandle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Panel {
    Files,
    Search,
    Git,
    Knowledge,
    Remote,
}

impl Panel {
    const ALL: [Panel; 5] = [
        Panel::Files,
        Panel::Search,
        Panel::Git,
        Panel::Knowledge,
        Panel::Remote,
    ];

    fn title(self) -> &'static str {
        match self {
            Panel::Files => "资源管理器",
            Panel::Search => "搜索",
            Panel::Git => "源代码管理",
            Panel::Knowledge => "知识库",
            Panel::Remote => "远程资源管理器",
        }
    }

    fn rows(self) -> &'static [&'static str] {
        match self {
            Panel::Files => &[
                "src/main/java/com/acme/order",
                "OrderService.java",
                "OrderController.java",
                "OrderRepository.java",
                "pom.xml",
                "README.md",
            ],
            Panel::Search => &["在项目中搜索…", "3 个结果，来自 2 个文件"],
            Panel::Git => &[
                "main",
                "OrderService.java  M",
                "OrderController.java  M",
                "pom.xml  U",
            ],
            Panel::Knowledge => &["Java 笔记", "工作记录", "阅读摘录"],
            Panel::Remote => &["生产环境", "测试环境", "本地 WSL"],
        }
    }

    fn icon(self) -> IconName {
        match self {
            Panel::Files => IconName::Folder,
            Panel::Search => IconName::Search,
            Panel::Git => IconName::GitBranch,
            Panel::Knowledge => IconName::BookOpen,
            Panel::Remote => IconName::Server,
        }
    }
}

const TERMINAL_TAB: &str = "终端";

impl AppShell {
    /// 创建外壳视图并聚焦窗口根节点（接收快捷键）。
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        Self {
            dark: true,
            tabs: vec!["OrderService.java", "OrderController.java", "pom.xml"],
            active: "OrderService.java",
            panel: Panel::Files,
            side_open: true,
            focus_mode: false,
            focus_handle,
        }
    }

    fn palette(&self) -> Palette {
        if self.dark {
            Palette::dark()
        } else {
            Palette::light()
        }
    }

    fn toggle_panel(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        if self.panel == panel && self.side_open {
            self.side_open = false;
        } else {
            self.panel = panel;
            self.side_open = true;
        }
        cx.notify();
    }

    fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        if !self.tabs.contains(&TERMINAL_TAB) {
            self.tabs.push(TERMINAL_TAB);
        }
        self.active = TERMINAL_TAB;
        cx.notify();
    }

    fn terminal_button(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = self.active == TERMINAL_TAB;
        div()
            .id("act-terminal")
            .flex()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_color(if active { p.accent_text } else { p.fg2 })
            .when(active, |this| this.bg(p.tint))
            .hover(move |style| style.bg(p.surface2).text_color(p.fg))
            .on_click(cx.listener(|this, _, window, cx| this.open_terminal(window, cx)))
            .child(Icon::new(IconName::SquareTerminal).with_size(px(22.)))
    }

    fn set_focus_mode(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_mode = on;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn render_activity(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let logo = div()
            .id("focus-enter")
            .flex()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(px(8.))
            .bg(p.tint)
            .text_color(p.accent_text)
            .text_size(px(15.))
            .font_weight(FontWeight::BOLD)
            .cursor_pointer()
            .hover(move |style| style.opacity(0.85))
            .on_click(cx.listener(|this, _, window, cx| this.set_focus_mode(true, window, cx)))
            .child("V");

        let mut column = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .w(px(60.))
            .h_full()
            .py(px(12.))
            .bg(p.side_bg)
            .border_r_1()
            .border_color(p.border)
            .flex_shrink_0()
            .child(logo)
            .child(div().w(px(16.)).h(px(1.)).bg(p.border).my(px(2.)));

        for (index, panel) in Panel::ALL.into_iter().enumerate() {
            let active = self.panel == panel && self.side_open;
            column = column.child(self.panel_button(panel, index, active, p, cx));
        }

        column = column.child(self.terminal_button(p, cx));

        column
            .child(div().flex_1())
            .child(self.static_activity_button("act-command", IconName::Command, p))
            .child(self.static_activity_button("act-settings", IconName::Settings, p))
    }

    fn panel_button(
        &self,
        panel: Panel,
        index: usize,
        active: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(("act", index))
            .flex()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_color(if active { p.accent_text } else { p.fg2 })
            .when(active, |this| this.bg(p.tint))
            .hover(move |style| style.bg(p.surface2).text_color(p.fg))
            .on_click(cx.listener(move |this, _, window, cx| this.toggle_panel(panel, window, cx)))
            .child(Icon::new(panel.icon()).with_size(px(22.)))
    }

    fn static_activity_button(
        &self,
        id: &'static str,
        icon: IconName,
        p: Palette,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_color(p.fg2)
            .hover(move |style| style.bg(p.surface2).text_color(p.fg))
            .child(Icon::new(icon).with_size(px(22.)))
    }

    fn render_sidebar(&self, p: Palette) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_hidden()
            .px(px(12.))
            .py(px(8.))
            .gap(px(2.));

        for (index, row) in self.panel.rows().iter().enumerate() {
            body = body.child(
                div()
                    .id(("side-row", index))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .text_color(if index == 0 && self.panel != Panel::Files {
                        p.fg
                    } else {
                        p.fg2
                    })
                    .text_size(px(13.))
                    .hover(move |style| style.bg(p.surface2))
                    .child(*row),
            );
        }

        div()
            .flex()
            .flex_col()
            .w(px(248.))
            .h_full()
            .flex_shrink_0()
            .bg(p.side_bg)
            .border_r_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .h(px(48.))
                    .px(px(16.))
                    .justify_between()
                    .text_color(p.fg)
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.panel.title()),
            )
            .child(body)
    }

    fn render_tabbar(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut strip = h_flex()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(8.))
            .bg(p.surface2);

        for (index, tab) in self.tabs.iter().enumerate() {
            let active = self.active == *tab;
            let title = *tab;
            let terminal = title == TERMINAL_TAB;
            let icon = if terminal {
                Some(IconName::SquareTerminal)
            } else {
                None
            };
            strip = strip.child(
                div()
                    .id(("tab", index))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(28.))
                    .px(px(12.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(if active { p.fg } else { p.fg2 })
                    .when(active, |this| this.bg(p.surface3))
                    .hover(move |style| style.text_color(p.fg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.active = title;
                        cx.notify();
                    }))
                    .when_some(icon, |this, icon| {
                        this.child(Icon::new(icon).with_size(px(14.)))
                    })
                    .child(title),
            );
        }

        let left = if self.focus_mode {
            Some(
                div()
                    .id("focus-exit")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(34.))
                    .rounded(px(8.))
                    .bg(p.tint)
                    .text_color(p.accent_text)
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .hover(move |style| style.opacity(0.85))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.set_focus_mode(false, window, cx);
                    }))
                    .child("V"),
            )
        } else {
            None
        };

        h_flex()
            .h(px(44.))
            .flex_shrink_0()
            .gap(px(8.))
            .px(px(20.))
            .bg(p.side_bg)
            .border_b_1()
            .border_color(p.border)
            .when_some(left, |this, left| this.child(left))
            .when(!self.focus_mode, |this| {
                this.child(
                    div()
                        .flex_1()
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
            })
            .child(strip)
            .child(div().w(px(8.)))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(window_button(
                        "win-min",
                        WindowControlArea::Min,
                        IconName::Minus,
                        p.surface2,
                        p.fg2,
                        p.surface3,
                    ))
                    .child(window_button(
                        "win-max",
                        WindowControlArea::Max,
                        IconName::Square,
                        p.surface2,
                        p.fg2,
                        p.surface3,
                    ))
                    .child(window_button(
                        "win-close",
                        WindowControlArea::Close,
                        IconName::X,
                        p.danger,
                        p.bg,
                        p.danger,
                    )),
            )
    }

    fn render_main(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.active;
        let tabbar = self.render_tabbar(p, cx);
        let is_terminal = active == TERMINAL_TAB;

        let content = if is_terminal {
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .bg(p.bg)
                .p(px(20.))
                .gap(px(8.))
                .text_color(p.fg2)
                .text_size(px(13.))
                .child(
                    div()
                        .text_color(p.fg)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("终端"),
                )
                .child(
                    "左侧会话列表与右侧终端内容区在阶段 1 接入 alacritty_terminal + portable-pty。",
                )
        } else {
            let language = if active.ends_with(".xml") {
                "XML"
            } else {
                "Java"
            };
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .px(px(20.))
                        .py(px(8.))
                        .flex_shrink_0()
                        .border_b_1()
                        .border_color(p.border)
                        .text_color(p.fg_muted)
                        .text_size(px(12.))
                        .child("src")
                        .child("›")
                        .child("main")
                        .child("›")
                        .child("java")
                        .child("›")
                        .child("com.acme.order")
                        .child("›")
                        .child(div().text_color(p.fg2).child(active)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .gap(px(8.))
                        .p(px(20.))
                        .bg(p.bg)
                        .text_size(px(13.))
                        .child(
                            div()
                                .text_color(p.fg)
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(active),
                        )
                        .child(div().text_color(p.fg_muted).child(format!(
                            "语言模式：{language} · 阶段 0 窗口骨架，编辑区在阶段 1 接入"
                        ))),
                )
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .bg(p.bg)
            .child(tabbar)
            .child(content)
            .child(
                h_flex()
                    .h(px(30.))
                    .flex_shrink_0()
                    .gap(px(12.))
                    .px(px(20.))
                    .bg(p.side_bg)
                    .border_t_1()
                    .border_color(p.border)
                    .text_color(p.fg2)
                    .text_size(px(12.))
                    .child("⊗ 0  ⚠ 0")
                    .child(div().flex_1())
                    .child("本地 · order-service")
                    .child("空格: 4")
                    .child("UTF-8")
                    .child("LF")
                    .child(if is_terminal {
                        "终端"
                    } else if active.ends_with(".xml") {
                        "XML"
                    } else {
                        "Java"
                    }),
            )
    }
}

fn window_button(
    id: &'static str,
    area: WindowControlArea,
    icon: IconName,
    background: gpui::Hsla,
    icon_color: gpui::Hsla,
    hover_background: gpui::Hsla,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded_full()
        .bg(background)
        .text_color(icon_color)
        .window_control_area(area)
        .hover(move |style| style.bg(hover_background))
        .child(Icon::new(icon).with_size(px(12.)))
}

impl Render for AppShell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let mut root = div()
            .id("app-root")
            .flex()
            .size_full()
            .bg(p.bg)
            .text_color(p.fg)
            .text_size(px(13.))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && this.focus_mode {
                    this.set_focus_mode(false, window, cx);
                }
            }));

        if !self.focus_mode {
            root = root.child(self.render_activity(p, cx));
            if self.side_open {
                root = root.child(self.render_sidebar(p));
            }
        }

        root.child(self.render_main(p, cx))
    }
}
