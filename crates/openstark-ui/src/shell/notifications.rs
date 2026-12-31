use super::*;

impl AppShell {
    /// 主动操作的即时反馈：只弹浮动提示，不写入通知历史。
    pub(super) fn show_toast(&mut self, message: impl Into<String>) {
        let (title, message) = split_notification(&message.into());
        self.toast = Some(ToastState {
            title,
            message,
            expanded: false,
            expires_at: std::time::Instant::now() + Duration::from_millis(3200),
        });
    }

    /// Git 等错误反馈：弹浮动错误提示并写入通知历史，避免在侧栏下方常驻报错文本。
    pub(super) fn show_error_notification(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.push_notification(&message, true);
    }

    /// 后台事件通知：写入通知历史（如远端连接、后台检查结果）。
    pub(super) fn show_background_notification(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.push_notification(&message, false);
    }

    pub(super) fn push_notification(&mut self, message: &str, toast: bool) {
        let (title, body) = split_notification(message);
        if toast {
            self.toast = Some(ToastState {
                title: title.clone(),
                message: body.clone(),
                expanded: false,
                expires_at: std::time::Instant::now() + Duration::from_millis(3200),
            });
        }
        self.notification_seq += 1;
        self.notifications.insert(
            0,
            NotificationEntry {
                id: self.notification_seq,
                title,
                text: body,
                time: local_time_hm(),
                expanded: false,
            },
        );
        self.notifications.truncate(30);
    }

    /// 自动关闭到期的浮动通知，返回是否有变化。展开查看详情时不自动关闭。
    pub(super) fn expire_toast(&mut self) -> bool {
        if let Some(toast) = &self.toast
            && !toast.expanded
            && std::time::Instant::now() >= toast.expires_at
        {
            self.toast = None;
            return true;
        }
        false
    }
}

/// 通知内容拆分：优先按第一个冒号分为「标题 / 内容」，否则首行作为标题，无多行时标题为「提示」。
pub(super) fn split_notification(text: &str) -> (String, String) {
    if let Some(index) = text.find(['：', ':'])
        && index > 0
        && index <= 32
        && let Some(delimiter) = text[index..].chars().next()
    {
        let title = text[..index].trim().to_owned();
        let body = text[index + delimiter.len_utf8()..].trim_start().to_owned();
        if !title.is_empty() && !body.is_empty() {
            return (title, body);
        }
    }
    if let Some((first, rest)) = text.split_once('\n') {
        let title = first.trim().to_owned();
        let body = rest.trim_start().to_owned();
        if !title.is_empty() && !body.is_empty() {
            return (title, body);
        }
    }
    ("提示".to_owned(), text.to_owned())
}

/// 通知内容是否超过默认展示行数（两行），用于决定是否显示「展开」按钮。
pub(super) fn notification_is_long(text: &str) -> bool {
    text.lines().count() > 2 || text.chars().count() > 48
}

/// 折叠态通知内容：保留标题外的前两行，超出部分以省略号截断。
pub(super) fn notification_preview(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() > 2 {
        return format!(
            "{}
{}…",
            lines[0], lines[1]
        );
    }
    if text.chars().count() > 48 {
        let cut: String = text.chars().take(46).collect();
        return format!("{cut}…");
    }
    text.to_owned()
}

impl AppShell {
    pub(super) fn render_notifications_popover(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (width, height) = self.notif_size;
        let mut list = div()
            .id("notifications-list")
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(6.))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        if self.notifications.is_empty() {
            list = list.child(
                div()
                    .py(px(24.))
                    .text_center()
                    .text_size(ui_px(12.))
                    .text_color(p.fg_muted)
                    .child("暂无通知"),
            );
        }
        for entry in &self.notifications {
            let id = entry.id;
            let expanded = entry.expanded;
            let long = notification_is_long(&entry.text);
            let mut body = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .flex_1()
                .min_w(px(0.))
                .child(
                    div()
                        .text_size(ui_px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg)
                        .child(entry.title.clone()),
                )
                .child(
                    div()
                        .text_size(ui_px(12.))
                        .text_color(p.fg2)
                        .child(if expanded {
                            entry.text.clone()
                        } else {
                            notification_preview(&entry.text)
                        }),
                );
            if long {
                body = body.child(
                    div()
                        .id(("notification-toggle", id as usize))
                        .self_start()
                        .text_size(ui_px(11.))
                        .text_color(p.accent_text)
                        .cursor_pointer()
                        .hover(move |style| style.text_color(p.accent))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(item) = this.notifications.iter_mut().find(|e| e.id == id) {
                                item.expanded = !item.expanded;
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }))
                        .child(if expanded { "收起" } else { "展开" }),
                );
            }
            body = body.child(
                div()
                    .text_size(ui_px(11.))
                    .text_color(p.fg_muted)
                    .child(entry.time.clone()),
            );
            list = list.child(
                div()
                    .id(("notification-item", id as usize))
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .hover(move |style| style.bg(p.surface3))
                    .child(body)
                    .child(
                        div()
                            .id(("notification-delete", id as usize))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(20.))
                            .rounded_full()
                            .cursor_pointer()
                            .text_color(p.fg_muted)
                            .hover(move |style| style.bg(p.surface3).text_color(p.fg))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.notifications.retain(|entry| entry.id != id);
                                cx.notify();
                            }))
                            .child(Icon::new(IconName::X).with_size(px(11.))),
                    ),
            );
        }
        div()
            .id("notifications-popover")
            .absolute()
            .left(px(ACTIVITY_WIDTH + 4.))
            .bottom(px(44.))
            .w(px(width))
            .h(px(height))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .rounded(px(16.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .justify_between()
                            .px(px(12.))
                            .py(px(10.))
                            .border_b_1()
                            .border_color(p.border)
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("通知"))
                            .child(
                                div()
                                    .id("notifications-clear")
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded(px(6.))
                                    .text_size(ui_px(12.))
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(move |style| style.bg(p.surface3))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.notifications.clear();
                                        cx.notify();
                                    }))
                                    .child("清空全部"),
                            ),
                    )
                    .child(list)
                    // 右边缘：拖动改宽
                    .child(
                        div()
                            .id("notif-resize-right")
                            .absolute()
                            .top(px(12.))
                            .bottom(px(12.))
                            .right(px(0.))
                            .w(px(6.))
                            .cursor_col_resize()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                    this.notif_resize_origin = Some((
                                        f32::from(event.position.x),
                                        f32::from(event.position.y),
                                        this.notif_size.0,
                                        this.notif_size.1,
                                        0,
                                    ));
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            )
                            .on_drag(NotifResize, |_, _, _, cx| cx.new(|_| NotifResizePreview)),
                    )
                    // 上边缘：向上拖动改高
                    .child(
                        div()
                            .id("notif-resize-top")
                            .absolute()
                            .top(px(0.))
                            .left(px(12.))
                            .right(px(12.))
                            .h(px(6.))
                            .cursor_row_resize()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                    this.notif_resize_origin = Some((
                                        f32::from(event.position.x),
                                        f32::from(event.position.y),
                                        this.notif_size.0,
                                        this.notif_size.1,
                                        1,
                                    ));
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            )
                            .on_drag(NotifResize, |_, _, _, cx| cx.new(|_| NotifResizePreview)),
                    )
                    // 右上角：宽高同时调整
                    .child(
                        div()
                            .id("notif-resize-corner")
                            .absolute()
                            .top(px(0.))
                            .right(px(0.))
                            .size(px(12.))
                            .cursor_nwse_resize()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                    this.notif_resize_origin = Some((
                                        f32::from(event.position.x),
                                        f32::from(event.position.y),
                                        this.notif_size.0,
                                        this.notif_size.1,
                                        2,
                                    ));
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            )
                            .on_drag(NotifResize, |_, _, _, cx| cx.new(|_| NotifResizePreview)),
                    ),
            )
    }
}

/// 右上角浮动通知状态。
pub(super) struct ToastState {
    /// 通知标题。
    pub(super) title: String,
    /// 通知内容。
    pub(super) message: String,
    /// 是否展开查看全部。
    pub(super) expanded: bool,
    /// 自动关闭时间点。
    pub(super) expires_at: std::time::Instant,
}

/// 通知历史条目。
pub(super) struct NotificationEntry {
    /// 唯一编号。
    pub(super) id: u64,
    /// 通知标题。
    pub(super) title: String,
    /// 通知内容。
    pub(super) text: String,
    /// 本地时间（HH:MM）。
    pub(super) time: String,
    /// 是否展开查看全部。
    pub(super) expanded: bool,
}

/// 通知弹层拖动改尺寸载荷。
#[derive(Clone, Copy)]
pub(super) struct NotifResize;

/// 通知弹层拖动改尺寸时的空预览。
pub(super) struct NotifResizePreview;

impl Render for NotifResizePreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
