//! 数据库侧栏面板与连接对话框。

use super::*;

impl AppShell {
    /// 打开连接对话框（新建或编辑）。
    pub(super) fn open_db_conn_dialog(
        &mut self,
        connection_id: Option<&str>,
        group_id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = match connection_id.and_then(|id| self.db.config.connection(id)) {
            Some(conn) => DbConnForm::from_connection(conn, true),
            None => DbConnForm {
                group_id: group_id.unwrap_or("").to_owned(),
                ..DbConnForm::default()
            },
        };
        self.set_db_conn_form(form, window, cx);
        cx.notify();
    }

    /// 把表单写入各输入框状态并显示对话框。
    pub(super) fn set_db_conn_form(
        &mut self,
        form: DbConnForm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.db_form_name
            .update(cx, |s, cx| s.set_value(form.name.clone(), window, cx));
        self.db_form_host
            .update(cx, |s, cx| s.set_value(form.host.clone(), window, cx));
        self.db_form_port
            .update(cx, |s, cx| s.set_value(form.port.clone(), window, cx));
        self.db_form_user
            .update(cx, |s, cx| s.set_value(form.user.clone(), window, cx));
        self.db_form_password
            .update(cx, |s, cx| s.set_value(form.password.clone(), window, cx));
        self.db_form_timeout
            .update(cx, |s, cx| s.set_value(form.timeout.clone(), window, cx));
        self.db_form_note
            .update(cx, |s, cx| s.set_value(form.note.clone(), window, cx));
        self.db_form_database
            .update(cx, |s, cx| s.set_value(form.database.clone(), window, cx));
        self.db_form_schema
            .update(cx, |s, cx| s.set_value(form.schema.clone(), window, cx));
        self.db_form_service.update(cx, |s, cx| {
            s.set_value(form.service_name.clone(), window, cx)
        });
        self.db_form_sid
            .update(cx, |s, cx| s.set_value(form.sid.clone(), window, cx));
        self.db_form_file
            .update(cx, |s, cx| s.set_value(form.file.clone(), window, cx));
        self.db_form_db_index
            .update(cx, |s, cx| s.set_value(form.db_index.clone(), window, cx));
        self.db_form_endpoints
            .update(cx, |s, cx| s.set_value(form.endpoints.clone(), window, cx));
        self.db_form_endpoint
            .update(cx, |s, cx| s.set_value(form.endpoint.clone(), window, cx));
        self.db_form_region
            .update(cx, |s, cx| s.set_value(form.region.clone(), window, cx));
        self.db_form_bucket
            .update(cx, |s, cx| s.set_value(form.bucket.clone(), window, cx));
        self.db_form_access_key
            .update(cx, |s, cx| s.set_value(form.access_key.clone(), window, cx));
        self.db_form_secret
            .update(cx, |s, cx| s.set_value(form.secret.clone(), window, cx));
        self.db_form_bootstrap
            .update(cx, |s, cx| s.set_value(form.bootstrap.clone(), window, cx));
        self.db_form_nameserver
            .update(cx, |s, cx| s.set_value(form.nameserver.clone(), window, cx));
        self.db_form_vhost
            .update(cx, |s, cx| s.set_value(form.vhost.clone(), window, cx));
        self.db.form = Some(form);
        cx.notify();
    }

    /// 读取输入框当前值合并进表单。
    pub(super) fn read_db_conn_form(&self, cx: &Context<Self>) -> DbConnForm {
        let mut form = self.db.form.clone().unwrap_or_default();
        form.name = self.db_form_name.read(cx).value().to_string();
        form.host = self.db_form_host.read(cx).value().to_string();
        form.port = self.db_form_port.read(cx).value().to_string();
        form.user = self.db_form_user.read(cx).value().to_string();
        form.password = self.db_form_password.read(cx).value().to_string();
        form.timeout = self.db_form_timeout.read(cx).value().to_string();
        form.note = self.db_form_note.read(cx).value().to_string();
        form.database = self.db_form_database.read(cx).value().to_string();
        form.schema = self.db_form_schema.read(cx).value().to_string();
        form.service_name = self.db_form_service.read(cx).value().to_string();
        form.sid = self.db_form_sid.read(cx).value().to_string();
        form.file = self.db_form_file.read(cx).value().to_string();
        form.db_index = self.db_form_db_index.read(cx).value().to_string();
        form.endpoints = self.db_form_endpoints.read(cx).value().to_string();
        form.endpoint = self.db_form_endpoint.read(cx).value().to_string();
        form.region = self.db_form_region.read(cx).value().to_string();
        form.bucket = self.db_form_bucket.read(cx).value().to_string();
        form.access_key = self.db_form_access_key.read(cx).value().to_string();
        form.secret = self.db_form_secret.read(cx).value().to_string();
        form.bootstrap = self.db_form_bootstrap.read(cx).value().to_string();
        form.nameserver = self.db_form_nameserver.read(cx).value().to_string();
        form.vhost = self.db_form_vhost.read(cx).value().to_string();
        form
    }

    /// 关闭连接对话框。
    pub(super) fn close_db_conn_dialog(&mut self, cx: &mut Context<Self>) {
        self.db.form = None;
        cx.notify();
    }

    /// 保存连接对话框：写入配置与凭据；`open_after` 为真时保存后打开数据库标签页。
    pub(super) fn save_db_conn_form(&mut self, open_after: bool, cx: &mut Context<Self>) {
        let form = self.read_db_conn_form(cx);
        let mut conn = match form.to_connection() {
            Ok(conn) => conn,
            Err(message) => {
                if let Some(current) = self.db.form.as_mut() {
                    current.error = Some(message);
                }
                cx.notify();
                return;
            }
        };
        let data_dir = self.data_dir.clone();
        let store = crate::db_credentials::store();
        let creds = CredentialManager::new(store);
        let id = self.db.config.upsert_connection(conn.clone());
        conn.id = id.clone();
        if let Err(err) = creds.set_password(&mut conn, &form.password, form.clear_password)
            && let Some(current) = self.db.form.as_mut()
        {
            current.error = Some(format!("保存密码失败：{err}"));
            cx.notify();
            return;
        }
        if let Err(err) = creds.set_secret(&mut conn, &form.secret, form.clear_secret)
            && let Some(current) = self.db.form.as_mut()
        {
            current.error = Some(format!("保存密钥失败：{err}"));
            cx.notify();
            return;
        }
        self.db.config.upsert_connection(conn.clone());
        self.db.save(data_dir.as_deref());
        self.db.form = None;
        if open_after {
            self.open_db_tab(&id, cx);
        }
        cx.notify();
    }

    /// 打开数据库一级标签页（每个连接仅一个）。
    pub(super) fn open_db_tab(&mut self, connection_id: &str, cx: &mut Context<Self>) {
        let Some(conn) = self.db.config.connection(connection_id).cloned() else {
            return;
        };
        let label = conn.tab_label();
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| matches!(&tab.content, TabContent::Database { connection_id: id } if id == connection_id))
        {
            self.active_tab = index;
            self.sync_preview_visibility(cx);
            cx.notify();
            return;
        }
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab {
            id,
            title: label,
            path: None,
            remote: None,
            dirty: false,
            transient: false,
            md_preview: None,
            md_mode: MdMode::Source,
            word_wrap: None,
            encoding: "UTF-8".to_owned(),
            eol: "LF".to_owned(),
            tab_size: 4,
            content: TabContent::Database {
                connection_id: connection_id.to_owned(),
            },
        });
        self.active_tab = self.tabs.len() - 1;
        self.sync_preview_visibility(cx);
        cx.notify();
    }

    /// 新建分组（无参数时为顶层分组）。
    pub(super) fn prompt_db_new_group(
        &mut self,
        parent_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_prompt(
            "新建分组",
            "分组名称",
            "",
            PromptAction::DbNewGroup(parent_id),
            window,
            cx,
        );
    }

    /// 重命名分组。
    pub(super) fn prompt_db_rename_group(
        &mut self,
        group_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .db
            .config
            .group(&group_id)
            .map(|g| g.name.clone())
            .unwrap_or_default();
        self.open_prompt(
            "重命名分组",
            "分组名称",
            &current,
            PromptAction::DbRenameGroup(group_id),
            window,
            cx,
        );
    }

    /// 删除分组（带确认）。
    pub(super) fn confirm_db_delete_group(&mut self, group_id: String, cx: &mut Context<Self>) {
        let Some(group) = self.db.config.group(&group_id).cloned() else {
            return;
        };
        let mut ids = vec![group_id.clone()];
        let mut index = 0;
        while index < ids.len() {
            let current = ids[index].clone();
            for child in &self.db.config.groups {
                if child.parent_id == current && !ids.contains(&child.id) {
                    ids.push(child.id.clone());
                }
            }
            index += 1;
        }
        let count = self
            .db
            .config
            .list
            .iter()
            .filter(|c| ids.contains(&c.group_id))
            .count();
        let message = if count > 0 {
            format!(
                "确定删除分组「{}」吗？其中的 {count} 个连接将移至「未分组」，连接配置不受影响。",
                group.name
            )
        } else {
            format!("确定删除分组「{}」吗？", group.name)
        };
        self.confirm = Some(ConfirmRequest {
            title: "删除分组",
            message,
            action: ConfirmAction::DeleteDbGroup(group_id),
            alternate: None,
            choose: false,
        });
        cx.notify();
    }

    /// 删除连接（带确认）。
    pub(super) fn confirm_db_delete_connection(
        &mut self,
        connection_id: String,
        cx: &mut Context<Self>,
    ) {
        let Some(conn) = self.db.config.connection(&connection_id).cloned() else {
            return;
        };
        self.confirm = Some(ConfirmRequest {
            title: "删除连接",
            message: format!(
                "确定删除数据库连接「{}」（{}）吗？此操作不可恢复。",
                conn.name,
                conn.addr_text()
            ),
            action: ConfirmAction::DeleteDbConnection(connection_id),
            alternate: None,
            choose: false,
        });
        cx.notify();
    }

    /// 复制连接。
    pub(super) fn db_duplicate_connection(&mut self, connection_id: &str, cx: &mut Context<Self>) {
        let Some(new_id) = self.db.config.duplicate_connection(connection_id) else {
            return;
        };
        // 复制凭据（密码 / 密钥）
        let data_dir = self.data_dir.clone();
        let store = crate::db_credentials::store();
        let creds = CredentialManager::new(store);
        if let Some(source) = self.db.config.connection(connection_id).cloned() {
            if let Ok(Some(password)) = creds.password(&source)
                && let Some(copy) = self.db.config.connection_mut(&new_id)
            {
                let _ = creds.set_password(copy, &password, false);
            }
            if let Ok(Some(secret)) = creds.secret(&source)
                && let Some(copy) = self.db.config.connection_mut(&new_id)
            {
                let _ = creds.set_secret(copy, &secret, false);
            }
        }
        let _ = data_dir;
        self.db.save(self.data_dir.as_deref());
        self.db.selected = Some(new_id);
        cx.notify();
    }

    /// 把连接移动到指定分组（空串为未分组）。
    pub(super) fn db_move_connection(
        &mut self,
        connection_id: &str,
        group_id: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(conn) = self.db.config.connection_mut(connection_id) {
            conn.group_id = group_id.to_owned();
        }
        self.db.save(self.data_dir.as_deref());
        cx.notify();
    }

    /// 删除分组后的数据清理。
    pub(super) fn db_delete_group(&mut self, group_id: &str, cx: &mut Context<Self>) {
        let mut ids = vec![group_id.to_owned()];
        let mut index = 0;
        while index < ids.len() {
            let current = ids[index].clone();
            for child in &self.db.config.groups {
                if child.parent_id == current && !ids.contains(&child.id) {
                    ids.push(child.id.clone());
                }
            }
            index += 1;
        }
        // 删除分组：按原型行为，连接归属清空为未分组并移除子分组
        for conn in &mut self.db.config.list {
            if ids.contains(&conn.group_id) {
                conn.group_id.clear();
            }
        }
        self.db.config.groups.retain(|g| !ids.contains(&g.id));
        for id in &ids {
            self.db.collapsed.remove(id);
        }
        self.db.save(self.data_dir.as_deref());
        cx.notify();
    }

    /// 删除连接后的数据与凭据清理。
    pub(super) fn db_delete_connection(&mut self, connection_id: &str, cx: &mut Context<Self>) {
        let store = crate::db_credentials::store();
        let creds = CredentialManager::new(store);
        if let Some(conn) = self.db.config.connection(connection_id).cloned() {
            let _ = creds.delete_all(&conn);
        }
        if self.db.config.remove_connection(connection_id) {
            self.db.forget(connection_id);
            self.db.save(self.data_dir.as_deref());
            // 关闭对应标签页
            let tab_id = format!("db:{connection_id}");
            let _ = tab_id;
            if let Some(index) = self.tabs.iter().position(|tab| {
                matches!(&tab.content, TabContent::Database { connection_id: id } if id == connection_id)
            }) {
                self.tabs.remove(index);
                if self.active_tab >= self.tabs.len() && self.active_tab > 0 {
                    self.active_tab = self.tabs.len() - 1;
                }
            }
        }
        cx.notify();
    }

    /// 渲染数据库侧栏面板。
    pub(super) fn render_db_panel(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .px(px(4.))
            .pt(px(2.))
            .pb(px(8.))
            .gap(px(4.))
            .text_size(ui_px(12.));

        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .mx(px(4.))
                .mt(px(4.))
                .mb(px(2.))
                .px(px(6.))
                .h(px(26.))
                .rounded(px(5.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .child(
                    Icon::new(IconName::Search)
                        .with_size(px(13.))
                        .text_color(p.fg_muted),
                )
                .child(Input::new(&self.db_search_input).small().w_full()),
        );

        let mut list = div()
            .id("db-tree")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .gap(px(1.))
            .overflow_y_scroll();

        let searching = !self.db.search.trim().is_empty();
        let groups = self.db.config.groups.clone();
        let roots: Vec<_> = groups
            .iter()
            .filter(|g| g.parent_id.is_empty() || self.db.config.group(&g.parent_id).is_none())
            .cloned()
            .collect();
        if roots.is_empty() && self.db.ungrouped().is_empty() {
            list = list.child(
                div()
                    .px(px(8.))
                    .py(px(16.))
                    .text_center()
                    .text_color(p.fg_muted)
                    .child(if searching {
                        "没有匹配的连接"
                    } else {
                        "还没有数据库连接\n点击上方 + 新建连接"
                    }),
            );
        }
        for group in roots {
            list = list.child(self.render_db_group(&group, 0, p, cx));
        }
        let ungrouped: Vec<DbConnection> = self.db.ungrouped().into_iter().cloned().collect();
        if !ungrouped.is_empty() {
            let mut header = div()
                .flex()
                .items_center()
                .gap(px(4.))
                .pl(px(2.))
                .pr(px(6.))
                .h(px(26.))
                .text_size(ui_px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg2);
            header = header
                .child(div().w(px(16.)))
                .child(
                    Icon::new(IconName::Folder)
                        .with_size(px(14.))
                        .text_color(p.fg_muted),
                )
                .child(div().flex_1().child("未分组"))
                .child(
                    div()
                        .text_size(ui_px(10.))
                        .text_color(p.fg_muted)
                        .child(ungrouped.len().to_string()),
                );
            list = list.child(header);
            for conn in ungrouped {
                list = list.child(self.render_db_connection_row(&conn, 1, p, cx));
            }
        }
        body = body.child(list);
        body
    }

    /// 递归渲染分组及其子分组 / 连接。
    pub(super) fn render_db_group(
        &mut self,
        group: &ConnGroup,
        depth: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let collapsed = self.db.is_collapsed(&group.id);
        let total = self.db.group_total(&group.id);
        let mut column = div().flex().flex_col();
        let group_id = group.id.clone();
        let group_id_menu = group.id.clone();
        let group_id_new = group.id.clone();
        let group_id_rename = group.id.clone();
        let group_id_delete = group.id.clone();
        column = column.child(
            div()
                .id(SharedString::from(format!("db-group-{}", group.id)))
                .flex()
                .items_center()
                .gap(px(3.))
                .pl(px(2. + depth as f32 * 12.))
                .pr(px(4.))
                .h(px(22.))
                .rounded(px(3.))
                .cursor_pointer()
                .text_size(ui_px(12.))
                .hover(move |style| style.bg(p.hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.db.toggle_group(&group_id);
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.context_menu = Some(ContextMenu {
                            kind: ContextMenuKind::DbGroup {
                                group_id: group_id_menu.clone(),
                            },
                            x: f32::from(event.position.x),
                            y: f32::from(event.position.y),
                        });
                        cx.notify();
                    }),
                )
                .child(
                    Icon::new(if collapsed {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    })
                    .with_size(px(11.))
                    .text_color(p.fg_muted),
                )
                .child(folder_icon(FolderKind::Normal, p))
                .child(div().flex_1().child(group.name.clone()))
                .child(
                    div()
                        .text_size(ui_px(10.))
                        .text_color(p.fg_muted)
                        .child(total.to_string()),
                ),
        );
        if collapsed {
            return column;
        }
        let members: Vec<DbConnection> = self
            .db
            .connections_in(&group.id)
            .into_iter()
            .cloned()
            .collect();
        for conn in members {
            column = column.child(self.render_db_connection_row(&conn, depth + 1, p, cx));
        }
        let children: Vec<_> = self
            .db
            .config
            .groups
            .iter()
            .filter(|g| g.parent_id == group.id)
            .cloned()
            .collect();
        for child in children {
            let recursion = self.render_db_group_owned(child, depth + 1, p, cx);
            column = column.child(recursion);
        }
        let _ = (group_id_new, group_id_rename, group_id_delete);
        column
    }

    /// `render_db_group` 的转发版本（避免借用冲突）。
    pub(super) fn render_db_group_owned(
        &mut self,
        group: ConnGroup,
        depth: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        self.render_db_group(&group, depth, p, cx)
            .into_any_element()
    }

    /// 渲染单条连接行：图标 + 名称 + 地址副标题 + 状态点。
    pub(super) fn render_db_connection_row(
        &mut self,
        conn: &DbConnection,
        depth: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id_click = conn.id.clone();
        let id_selected = conn.id.clone();
        let id_dbl = conn.id.clone();
        let id_menu = conn.id.clone();
        let selected = self.db.selected.as_deref() == Some(conn.id.as_str());
        let state = self.db.state(&conn.id);
        let dot = match state {
            DbConnectionState::Connected => p.success,
            DbConnectionState::Connecting => p.warn,
            DbConnectionState::Failed => p.danger,
            DbConnectionState::Idle => p.border,
        };
        div()
            .id(SharedString::from(format!("db-conn-{}", conn.id)))
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(2. + depth as f32 * 12.))
            .pr(px(6.))
            .h(px(36.))
            .rounded(px(5.))
            .cursor_pointer()
            .when(selected, |this| this.bg(p.row_selected))
            .hover(move |style| style.bg(p.hover))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.db.selected = Some(id_click.clone());
                if event.click_count() >= 2 {
                    this.open_db_tab(&id_dbl, cx);
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.db.selected = Some(id_selected.clone());
                    this.context_menu = Some(ContextMenu {
                        kind: ContextMenuKind::DbConnection {
                            connection_id: id_menu.clone(),
                        },
                        x: f32::from(event.position.x),
                        y: f32::from(event.position.y),
                    });
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::Database)
                            .with_size(px(14.))
                            .text_color(p.accent_text),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .child(
                        div()
                            .text_size(ui_px(12.))
                            .text_color(p.fg)
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(conn.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(ui_px(10.))
                            .text_color(p.fg_muted)
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(conn.addr_text()),
                    ),
            )
            .child(
                div()
                    .w(px(7.))
                    .h(px(7.))
                    .rounded_full()
                    .bg(dot)
                    .flex_shrink_0(),
            )
            .into_any_element()
    }

    /// 渲染数据库连接对话框。
    pub(super) fn render_db_conn_dialog(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let form = self.db.form.clone().unwrap_or_default();
        let title = if form.id.is_empty() {
            "新建连接"
        } else {
            "编辑连接"
        };
        let input_row = |label: &'static str, input: gpui::AnyElement| -> gpui::AnyElement {
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .flex_1()
                .min_w(px(0.))
                .child(
                    div()
                        .text_size(ui_px(11.))
                        .text_color(p.fg_muted)
                        .child(label),
                )
                .child(input)
                .into_any_element()
        };
        let type_select = |next: DbType, p: Palette, cx: &mut Context<Self>| {
            let active = form.db_type == next;
            div()
                .id(SharedString::from(format!("db-type-{}", next.label())))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .h(px(26.))
                .rounded(px(5.))
                .text_size(ui_px(11.))
                .cursor_pointer()
                .bg(if active { p.accent } else { p.surface2 })
                .text_color(if active { gpui::white() } else { p.fg2 })
                .on_click(cx.listener(move |this, _, window, cx| {
                    let mut form = this.read_db_conn_form(cx);
                    form.set_type(next);
                    this.set_db_conn_form(form, window, cx);
                }))
                .child(next.label())
        };

        let mut dialog = div()
            .id("db-conn-dialog")
            .w(px(560.))
            .max_h(px(620.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(16.))
            .rounded(px(7.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .overflow_hidden()
            .child(
                div()
                    .text_size(ui_px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            );

        // 类型选择：两行分组
        let mut type_rows = div().flex().flex_col().gap(px(6.));
        for (label, types) in openstark_db::TYPE_GROUPS {
            let mut row = h_flex().items_center().gap(px(4.));
            row = row.child(
                div()
                    .w(px(92.))
                    .flex_shrink_0()
                    .text_size(ui_px(10.))
                    .text_color(p.fg_muted)
                    .child(label),
            );
            for t in types {
                row = row.child(type_select(*t, p, cx));
            }
            type_rows = type_rows.child(row);
        }
        dialog = dialog.child(type_rows);

        // 名称 / 分组 / 超时
        dialog = dialog.child(h_flex().gap(px(8.)).child(input_row(
            "名称",
            Input::new(&self.db_form_name).small().into_any_element(),
        )));
        // 分组以分段按钮呈现（选择后写入 form.group_id）
        let mut group_row = h_flex().items_center().gap(px(4.)).flex_wrap().child(
            div()
                .text_size(ui_px(11.))
                .text_color(p.fg_muted)
                .child("分组")
                .mr(px(4.)),
        );
        let group_choices: Vec<(String, String)> =
            std::iter::once(("".to_owned(), "未分组".to_owned()))
                .chain(
                    self.db
                        .config
                        .groups
                        .iter()
                        .map(|g| (g.id.clone(), self.db.config.group_path(&g.id))),
                )
                .collect();
        for (gid, label) in group_choices {
            let active = (gid.is_empty() && form.group_id.is_empty())
                || (!gid.is_empty() && form.group_id == gid);
            let chosen = gid.clone();
            group_row = group_row.child(
                div()
                    .id(SharedString::from(format!(
                        "db-group-choice-{}",
                        if gid.is_empty() { "none" } else { &gid }
                    )))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .text_size(ui_px(11.))
                    .cursor_pointer()
                    .bg(if active { p.surface } else { p.surface2 })
                    .text_color(if active { p.fg } else { p.fg_muted })
                    .when(active, |this| this.font_weight(FontWeight::SEMIBOLD))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(form) = this.db.form.as_mut() {
                            form.group_id = chosen.clone();
                        }
                        cx.notify();
                    }))
                    .child(label),
            );
        }
        dialog = dialog.child(group_row);

        let mut fields = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .id("db-form-scroll")
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex_1();
        // 连接地址区
        if form.db_type.uses_addr() {
            fields = fields.child(
                h_flex()
                    .gap(px(8.))
                    .child(input_row(
                        "主机 / IP",
                        Input::new(&self.db_form_host).small().into_any_element(),
                    ))
                    .child(div().w(px(86.)).child(input_row(
                        "端口",
                        Input::new(&self.db_form_port).small().into_any_element(),
                    ))),
            );
            if form.user_field_visible() {
                fields = fields.child(
                    h_flex()
                        .gap(px(8.))
                        .child(input_row(
                            "用户名",
                            Input::new(&self.db_form_user).small().into_any_element(),
                        ))
                        .child(input_row(
                            "密码",
                            Input::new(&self.db_form_password)
                                .small()
                                .into_any_element(),
                        )),
                );
            } else {
                fields = fields.child(
                    h_flex().gap(px(8.)).child(input_row(
                        "密码",
                        Input::new(&self.db_form_password)
                            .small()
                            .into_any_element(),
                    )),
                );
            }
            if form.had_password && form.password_field_visible() {
                fields = fields.child(
                    div()
                        .text_size(ui_px(10.))
                        .text_color(p.fg_muted)
                        .child("已保存密码，留空保持不变"),
                );
            }
        }
        // 各类型专属区
        match form.db_type {
            DbType::Mysql => {
                fields = fields.child(
                    h_flex()
                        .gap(px(8.))
                        .child(input_row(
                            "数据库",
                            Input::new(&self.db_form_database)
                                .small()
                                .into_any_element(),
                        ))
                        .child(input_row(
                            "Schema",
                            div()
                                .text_size(ui_px(11.))
                                .text_color(p.fg_muted)
                                .child("字符集 utf8mb4 · SSL prefer")
                                .into_any_element(),
                        )),
                );
            }
            DbType::Postgres => {
                fields = fields.child(
                    h_flex()
                        .gap(px(8.))
                        .child(input_row(
                            "数据库",
                            Input::new(&self.db_form_database)
                                .small()
                                .into_any_element(),
                        ))
                        .child(input_row(
                            "Schema",
                            Input::new(&self.db_form_schema).small().into_any_element(),
                        )),
                );
            }
            DbType::Doris => {
                fields = fields.child(input_row(
                    "数据库",
                    Input::new(&self.db_form_database)
                        .small()
                        .into_any_element(),
                ));
            }
            DbType::Oracle => {
                fields = fields.child(
                    h_flex()
                        .gap(px(8.))
                        .child(input_row(
                            "服务名",
                            Input::new(&self.db_form_service).small().into_any_element(),
                        ))
                        .child(input_row(
                            "SID",
                            Input::new(&self.db_form_sid).small().into_any_element(),
                        ))
                        .child(input_row(
                            "Schema",
                            Input::new(&self.db_form_schema).small().into_any_element(),
                        )),
                );
            }
            DbType::Sqlite | DbType::Duckdb => {
                fields = fields.child(input_row(
                    "数据库文件",
                    h_flex()
                        .gap(px(6.))
                        .child(Input::new(&self.db_form_file).small().flex_1())
                        .child(
                            div()
                                .id("db-file-pick")
                                .px(px(10.))
                                .h(px(26.))
                                .flex()
                                .items_center()
                                .rounded(px(5.))
                                .bg(p.surface2)
                                .text_size(ui_px(11.))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.pick_db_file(window, cx);
                                }))
                                .child("选择"),
                        )
                        .into_any_element(),
                ));
            }
            DbType::Redis => {
                fields = fields.child(
                    h_flex()
                        .gap(px(8.))
                        .child(input_row(
                            "DB 索引",
                            Input::new(&self.db_form_db_index)
                                .small()
                                .into_any_element(),
                        ))
                        .child(input_row(
                            "认证方式",
                            div()
                                .text_size(ui_px(11.))
                                .text_color(p.fg_muted)
                                .child(format!("{} · TLS {}", form.auth, form.tls))
                                .into_any_element(),
                        )),
                );
            }
            DbType::Etcd => {
                fields = fields.child(input_row(
                    "Endpoints",
                    Input::new(&self.db_form_endpoints)
                        .small()
                        .into_any_element(),
                ));
            }
            DbType::S3 => {
                fields = fields.child(
                    h_flex()
                        .gap(px(8.))
                        .child(input_row(
                            "Endpoint",
                            Input::new(&self.db_form_endpoint)
                                .small()
                                .into_any_element(),
                        ))
                        .child(input_row(
                            "Region",
                            Input::new(&self.db_form_region).small().into_any_element(),
                        )),
                );
                fields = fields.child(
                    h_flex()
                        .gap(px(8.))
                        .child(input_row(
                            "Bucket",
                            Input::new(&self.db_form_bucket).small().into_any_element(),
                        ))
                        .child(input_row(
                            "Access Key",
                            Input::new(&self.db_form_access_key)
                                .small()
                                .into_any_element(),
                        )),
                );
                fields = fields.child(input_row(
                    "Secret Key",
                    Input::new(&self.db_form_secret).small().into_any_element(),
                ));
            }
            DbType::Kafka => {
                fields = fields.child(input_row(
                    "Bootstrap 服务器",
                    Input::new(&self.db_form_bootstrap)
                        .small()
                        .into_any_element(),
                ));
            }
            DbType::Rocketmq => {
                fields = fields.child(input_row(
                    "NameServer",
                    Input::new(&self.db_form_nameserver)
                        .small()
                        .into_any_element(),
                ));
            }
            DbType::Rabbitmq => {
                fields = fields.child(input_row(
                    "Virtual Host",
                    Input::new(&self.db_form_vhost).small().into_any_element(),
                ));
            }
        }
        // 通用区
        fields = fields.child(
            h_flex()
                .gap(px(8.))
                .child(div().w(px(100.)).child(input_row(
                    "超时（秒）",
                    Input::new(&self.db_form_timeout).small().into_any_element(),
                )))
                .child(input_row(
                    "备注",
                    Input::new(&self.db_form_note).small().into_any_element(),
                )),
        );
        fields = fields.child(
            div()
                .text_size(ui_px(10.))
                .text_color(p.fg_muted)
                .child("连接配置保存在安装目录 data/databases/databases.toml，密码与密钥以系统凭据加密后保存，不写入工作区。"),
        );
        if let Some(error) = &form.error {
            fields = fields.child(
                div()
                    .text_size(ui_px(11.))
                    .text_color(p.danger)
                    .child(error.clone()),
            );
        }
        dialog = dialog.child(fields);

        // 底部按钮
        dialog = dialog.child(
            h_flex()
                .justify_end()
                .gap(px(8.))
                .pt(px(4.))
                .child(
                    div()
                        .id("db-dialog-cancel")
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .bg(p.surface2)
                        .text_size(ui_px(12.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.close_db_conn_dialog(cx)))
                        .child("取消"),
                )
                .child(
                    div()
                        .id("db-dialog-save")
                        .px(px(14.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .bg(p.accent)
                        .text_color(gpui::white())
                        .text_size(ui_px(12.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.save_db_conn_form(false, cx)))
                        .child("保存"),
                )
                .child(
                    div()
                        .id("db-dialog-save-open")
                        .px(px(14.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .bg(p.accent)
                        .text_color(gpui::white())
                        .text_size(ui_px(12.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.save_db_conn_form(true, cx)))
                        .child("保存并打开"),
                ),
        );

        div()
            .id("db-dialog-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(60.))
            .bg(p.overlay)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.db.form = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(dialog),
            )
    }

    /// 选择 SQLite / DuckDB 文件（系统文件选择框）。
    pub(super) fn pick_db_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择数据库文件".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let text = path.to_string_lossy().into_owned();
                let _ = this.update_in(cx, |shell, window, cx| {
                    if let Some(form) = shell.db.form.as_mut() {
                        form.file = text.clone();
                    }
                    shell
                        .db_form_file
                        .update(cx, |state, cx| state.set_value(text, window, cx));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// 渲染数据库工作区（B1 阶段：连接信息占位，驱动在 B2 接入）。
    pub(super) fn render_db_workspace(
        &mut self,
        p: Palette,
        connection_id: &str,
        _cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(conn) = self.db.config.connection(connection_id).cloned() else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.fg_muted)
                .child("连接已被删除");
        };
        let state = self.db.state(connection_id);
        let mut page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .p(px(16.))
            .gap(px(10.))
            .text_size(ui_px(12.));
        page = page.child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    div()
                        .text_size(ui_px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(conn.name.clone()),
                )
                .child(
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .bg(p.surface2)
                        .text_size(ui_px(10.))
                        .text_color(p.fg_muted)
                        .child(state.label()),
                ),
        );
        page = page.child(div().text_color(p.fg2).child(format!(
            "{} · {}",
            conn.db_type.label(),
            conn.addr_text()
        )));
        page = page.child(
            div()
                .text_color(p.fg_muted)
                .text_size(ui_px(11.))
                .child(format!(
                    "连接超时 {} 秒 · 驱动接入后在此显示工作区",
                    conn.timeout
                )),
        );
        page
    }
}

impl AppShell {
    /// 数据库侧栏搜索框的输入订阅：同步搜索词到面板状态。
    pub(super) fn subscribe_db_inputs(&mut self, cx: &mut Context<Self>) {
        let db_search_sub = cx.subscribe(
            &self.db_search_input,
            |this: &mut Self, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.db.search = this.db_search_input.read(cx).value().to_string();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    cx.notify();
                }
                _ => {}
            },
        );
        self.subscriptions.push(db_search_sub);
    }
}
