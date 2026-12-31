//! 数据库侧栏界面状态：连接配置、折叠分组、连接对话框表单与连接状态。

use std::collections::{HashMap, HashSet};
use std::path::Path;

use openstark_db::{DbConfig, DbConnection, DbType};

/// 全局凭据存储：应用内统一走 Windows 凭据管理器（keyring）。
pub mod credentials {
    use std::sync::OnceLock;

    use openstark_db::{KeyringSecretStore, MemorySecretStore, SecretStore};

    static STORE: OnceLock<Box<dyn SecretStore>> = OnceLock::new();

    /// 取全局凭据存储（首次调用创建）。
    pub fn store() -> &'static dyn SecretStore {
        STORE
            .get_or_init(|| {
                if std::env::var_os("OPENSTARK_TEST_SECRETS").is_some() {
                    Box::new(MemorySecretStore::default())
                } else {
                    Box::new(KeyringSecretStore)
                }
            })
            .as_ref()
    }
}

/// 连接运行状态（连接管理阶段只区分未连接 / 已连接；实际驱动在 B2 起接入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DbConnectionState {
    /// 未连接。
    #[default]
    Idle,
    /// 连接中。
    Connecting,
    /// 已连接。
    Connected,
    /// 连接失败。
    Failed,
}

impl DbConnectionState {
    /// 状态中文名。
    pub fn label(self) -> &'static str {
        match self {
            DbConnectionState::Idle => "未连接",
            DbConnectionState::Connecting => "连接中",
            DbConnectionState::Connected => "已连接",
            DbConnectionState::Failed => "连接失败",
        }
    }
}

/// 连接对话框表单状态（全部字段为字符串，便于直接绑定输入框）。
#[derive(Debug, Clone)]
pub struct DbConnForm {
    /// 编辑中的连接 id（空表示新建）。
    pub id: String,
    /// 所属分组。
    pub group_id: String,
    /// 名称。
    pub name: String,
    /// 连接类型（下拉选择）。
    pub db_type: DbType,
    /// 主机 / IP。
    pub host: String,
    /// 端口。
    pub port: String,
    /// 用户名。
    pub user: String,
    /// 新输入的密码（留空保持原密码）。
    pub password: String,
    /// 是否清除已保存密码。
    pub clear_password: bool,
    /// 超时（秒）。
    pub timeout: String,
    /// 备注。
    pub note: String,
    /// 数据库名。
    pub database: String,
    /// 字符集。
    pub charset: String,
    /// SSL 模式。
    pub ssl: String,
    /// Schema。
    pub schema: String,
    /// Oracle 连接方式。
    pub connect_type: String,
    /// Oracle 服务名。
    pub service_name: String,
    /// Oracle SID。
    pub sid: String,
    /// Oracle 角色。
    pub role: String,
    /// SQLite / DuckDB 文件路径。
    pub file: String,
    /// 只读打开。
    pub readonly: bool,
    /// Redis / ETCD 认证方式。
    pub auth: String,
    /// Redis DB 索引。
    pub db_index: String,
    /// 启用 TLS。
    pub tls: bool,
    /// ETCD Endpoints。
    pub endpoints: String,
    /// S3 Endpoint。
    pub endpoint: String,
    /// S3 Region。
    pub region: String,
    /// S3 Bucket。
    pub bucket: String,
    /// S3 Access Key。
    pub access_key: String,
    /// 新输入的 Secret Key（留空保持原值）。
    pub secret: String,
    /// 是否清除已保存 Secret。
    pub clear_secret: bool,
    /// S3 path-style。
    pub path_style: bool,
    /// Kafka Bootstrap。
    pub bootstrap: String,
    /// Kafka 安全协议。
    pub security: String,
    /// Kafka SASL 机制。
    pub sasl_mechanism: String,
    /// RocketMQ NameServer。
    pub nameserver: String,
    /// RabbitMQ Virtual Host。
    pub vhost: String,
    /// 编辑前是否已有密码（用于占位提示「已保存，留空保持不变」）。
    pub had_password: bool,
    /// 编辑前是否已有 Secret。
    pub had_secret: bool,
    /// 表单错误（校验失败时显示）。
    pub error: Option<String>,
}

impl Default for DbConnForm {
    fn default() -> Self {
        let mut form = Self::from_connection(&DbConnection::default(), false);
        form.port = DbType::Mysql.default_port().to_string();
        form.user = DbType::Mysql.default_user().to_owned();
        form
    }
}

impl DbConnForm {
    /// 从已保存连接构造编辑表单；`existing` 表示编辑已有连接。
    pub fn from_connection(conn: &DbConnection, existing: bool) -> Self {
        Self {
            id: if existing {
                conn.id.clone()
            } else {
                String::new()
            },
            group_id: conn.group_id.clone(),
            name: conn.name.clone(),
            db_type: conn.db_type,
            host: conn.host.clone(),
            port: conn.effective_port().to_string(),
            user: conn.user.clone(),
            password: String::new(),
            clear_password: false,
            timeout: conn.timeout.max(1).to_string(),
            note: conn.note.clone(),
            database: conn.database.clone(),
            charset: conn.charset.clone(),
            ssl: conn.ssl.clone(),
            schema: conn.schema.clone(),
            connect_type: conn.connect_type.clone(),
            service_name: conn.service_name.clone(),
            sid: conn.sid.clone(),
            role: conn.role.clone(),
            file: conn.file.clone(),
            readonly: conn.readonly,
            auth: conn.auth.clone(),
            db_index: conn.db_index.to_string(),
            tls: conn.tls,
            endpoints: conn.endpoints.clone(),
            endpoint: conn.endpoint.clone(),
            region: conn.region.clone(),
            bucket: conn.bucket.clone(),
            access_key: conn.access_key.clone(),
            secret: String::new(),
            clear_secret: false,
            path_style: conn.path_style,
            bootstrap: conn.bootstrap.clone(),
            security: conn.security.clone(),
            sasl_mechanism: conn.sasl_mechanism.clone(),
            nameserver: conn.nameserver.clone(),
            vhost: conn.vhost.clone(),
            had_password: conn.has_password,
            had_secret: conn.has_secret,
            error: None,
        }
    }

    /// 切换连接类型时：补默认端口与默认用户（仅在仍为旧类型默认值时）。
    pub fn set_type(&mut self, next: DbType) {
        let prev = self.db_type;
        if self.port.trim().is_empty() || self.port == prev.default_port().to_string() {
            self.port = next.default_port().to_string();
        }
        if self.user.trim().is_empty() || self.user == prev.default_user() {
            self.user = next.default_user().to_owned();
        }
        if prev != next {
            if next.is_file() {
                self.readonly = false;
            }
            if next == DbType::Etcd && self.auth != "none" && self.auth != "password" {
                self.auth = "none".into();
            }
        }
        self.db_type = next;
    }

    /// 校验表单并转换为连接配置（保留原连接上的 has_password / has_secret 标记）。
    pub fn to_connection(&self) -> Result<DbConnection, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("请填写连接名称".into());
        }
        let timeout = self
            .timeout
            .trim()
            .parse::<u32>()
            .unwrap_or(10)
            .clamp(1, 120);
        let port = self.port.trim().parse::<u16>().unwrap_or(0);
        let db_index = self
            .db_index
            .trim()
            .parse::<i32>()
            .unwrap_or(0)
            .clamp(0, 15);

        let needs_host = matches!(
            self.db_type,
            DbType::Mysql
                | DbType::Oracle
                | DbType::Postgres
                | DbType::Doris
                | DbType::Redis
                | DbType::Rabbitmq
        );
        if needs_host && self.host.trim().is_empty() {
            return Err("请填写主机 / IP".into());
        }
        if self.db_type.is_file() && self.file.trim().is_empty() {
            return Err("请选择数据库文件".into());
        }
        if self.db_type == DbType::Etcd && self.endpoints.trim().is_empty() {
            return Err("请填写 ETCD Endpoints".into());
        }
        if self.db_type == DbType::Kafka && self.bootstrap.trim().is_empty() {
            return Err("请填写 Kafka Bootstrap 服务器".into());
        }
        if self.db_type == DbType::Rocketmq && self.nameserver.trim().is_empty() {
            return Err("请填写 RocketMQ NameServer".into());
        }
        if self.db_type == DbType::S3 && self.endpoint.trim().is_empty() {
            return Err("请填写 S3 Endpoint".into());
        }

        let mut conn = DbConnection::new(self.id.clone(), name, self.db_type);
        conn.group_id = self.group_id.clone();
        conn.host = self.host.trim().to_owned();
        conn.port = port;
        conn.user = self.user.trim().to_owned();
        conn.timeout = timeout;
        conn.note = self.note.trim().to_owned();
        conn.database = self.database.trim().to_owned();
        conn.charset = self.charset.clone();
        conn.ssl = self.ssl.clone();
        conn.schema = self.schema.trim().to_owned();
        conn.connect_type = self.connect_type.clone();
        conn.service_name = self.service_name.trim().to_owned();
        conn.sid = self.sid.trim().to_owned();
        conn.role = self.role.clone();
        conn.file = self.file.trim().to_owned();
        conn.readonly = self.readonly;
        conn.auth = self.auth.clone();
        conn.db_index = db_index;
        conn.tls = self.tls;
        conn.endpoints = self.endpoints.trim().to_owned();
        conn.endpoint = self.endpoint.trim().to_owned();
        conn.region = self.region.trim().to_owned();
        conn.bucket = self.bucket.trim().to_owned();
        conn.access_key = self.access_key.trim().to_owned();
        conn.path_style = self.path_style;
        conn.bootstrap = self.bootstrap.trim().to_owned();
        conn.security = self.security.clone();
        conn.sasl_mechanism = self.sasl_mechanism.clone();
        conn.nameserver = self.nameserver.trim().to_owned();
        conn.vhost = self.vhost.trim().to_owned();
        // 保留已保存标记：实际读写由 CredentialManager 在保存时处理。
        conn.has_password = self.had_password;
        conn.has_secret = self.had_secret;
        Ok(conn)
    }

    /// 是否需要显示密码输入框（按类型与认证方式决定）。
    pub fn password_field_visible(&self) -> bool {
        match self.db_type {
            DbType::Redis => self.auth != "none",
            DbType::Etcd => self.auth == "password",
            DbType::Kafka => self.security.starts_with("SASL"),
            DbType::Sqlite | DbType::Duckdb | DbType::S3 | DbType::Rocketmq => false,
            _ => true,
        }
    }

    /// 是否需要显示用户名输入框。
    pub fn user_field_visible(&self) -> bool {
        if !self.db_type.uses_addr() {
            return matches!(self.db_type, DbType::Etcd | DbType::Kafka);
        }
        match self.db_type {
            DbType::Redis => self.auth == "username",
            _ => true,
        }
    }

    /// 是否需要显示 Secret Key 输入框（S3 / RocketMQ）。
    pub fn secret_field_visible(&self) -> bool {
        matches!(self.db_type, DbType::S3 | DbType::Rocketmq) || self.db_type == DbType::S3
    }
}

/// 数据库侧栏状态。
#[derive(Default)]
pub struct DbPanelState {
    /// 已保存的连接配置。
    pub config: DbConfig,
    /// 侧栏搜索词。
    pub search: String,
    /// 折叠的分组标识。
    pub collapsed: HashSet<String>,
    /// 当前选中的连接（用于高亮与右键菜单目标）。
    pub selected: Option<String>,
    /// 连接运行状态（连接 id -> 状态）。
    pub states: HashMap<String, DbConnectionState>,
    /// 连接对话框表单（`Some` 时显示对话框）。
    pub form: Option<DbConnForm>,
    /// 待删除确认的提示文本（由确认框处理）。
    pub pending_delete_for_group: String,
    /// 最近一次刷新时是否发生了配置变化（用于渲染）。
    pub dirty: bool,
}

impl DbPanelState {
    /// 从数据目录加载连接配置。
    pub fn load(data_dir: Option<&Path>) -> Self {
        let config = data_dir.map(DbConfig::load).unwrap_or_default();
        Self {
            config,
            ..Self::default()
        }
    }

    /// 当前可见的连接（按搜索词过滤）。
    pub fn visible(&self) -> Vec<&DbConnection> {
        self.config.filter(&self.search)
    }

    /// 连接状态。
    pub fn state(&self, id: &str) -> DbConnectionState {
        self.states.get(id).copied().unwrap_or_default()
    }

    /// 设置连接状态并返回旧值是否为变化。
    pub fn set_state(&mut self, id: &str, state: DbConnectionState) {
        self.states.insert(id.to_owned(), state);
    }

    /// 删除连接后清理运行状态。
    pub fn forget(&mut self, id: &str) {
        self.states.remove(id);
        if self.selected.as_deref() == Some(id) {
            self.selected = None;
        }
        if self.form.as_ref().is_some_and(|f| f.id == id) {
            self.form = None;
        }
    }

    /// 分组是否折叠；搜索时强制展开。
    pub fn is_collapsed(&self, group_id: &str) -> bool {
        self.search.trim().is_empty() && self.collapsed.contains(group_id)
    }

    /// 切换分组折叠。
    pub fn toggle_group(&mut self, group_id: &str) {
        if !self.collapsed.remove(group_id) {
            self.collapsed.insert(group_id.to_owned());
        }
    }

    /// 分组内的直接连接（按配置顺序）。
    pub fn connections_in(&self, group_id: &str) -> Vec<&DbConnection> {
        self.config
            .list
            .iter()
            .filter(|c| c.group_id == group_id)
            .collect()
    }

    /// 分组树统计：自身 + 全部后代分组的连接数。
    pub fn group_total(&self, group_id: &str) -> usize {
        let mut total = self.connections_in(group_id).len();
        for child in self
            .config
            .groups
            .iter()
            .filter(|g| g.parent_id == group_id)
        {
            total += self.group_total(&child.id);
        }
        total
    }

    /// 未分组连接（`group_id` 为空或引用不存在的分组）。
    pub fn ungrouped(&self) -> Vec<&DbConnection> {
        self.config
            .list
            .iter()
            .filter(|c| c.group_id.is_empty() || self.config.group(&c.group_id).is_none())
            .collect()
    }

    /// 保存配置到数据目录（失败时记日志，不阻断界面）。
    pub fn save(&self, data_dir: Option<&Path>) {
        if let Some(dir) = data_dir
            && let Err(err) = self.config.save(dir)
        {
            tracing::warn!(error = %err, "保存数据库连接配置失败");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DbConnForm, DbPanelState};
    use openstark_db::DbType;

    fn sample_state() -> DbPanelState {
        let mut state = DbPanelState::default();
        let group = state.config.add_group("生产环境", "");
        let child = state.config.add_group("订单服务", group.clone());
        let mut a = openstark_db::DbConnection::new("", "order-mysql", DbType::Mysql);
        a.group_id = child.clone();
        let id = state.config.upsert_connection(a);
        state
            .config
            .upsert_connection(openstark_db::DbConnection::new(
                "db-9",
                "local-sqlite",
                DbType::Sqlite,
            ));
        state.selected = Some(id);
        state
    }

    #[test]
    fn tree_counts_and_filtering() {
        let state = sample_state();
        let group = state.config.groups[0].id.clone();
        assert_eq!(state.group_total(&group), 1);
        assert_eq!(state.connections_in(&group).len(), 0);
        assert_eq!(state.ungrouped().len(), 1);
        assert_eq!(state.visible().len(), 2);

        let mut filtered = sample_state();
        filtered.search = "sqlite".into();
        assert_eq!(filtered.visible().len(), 1);
        assert!(!filtered.is_collapsed(&group), "搜索时分组强制展开");
        filtered.search.clear();
        assert!(!filtered.is_collapsed(&group));
        filtered.toggle_group(&group);
        assert!(filtered.is_collapsed(&group));
    }

    #[test]
    fn form_validation_and_type_switch() {
        let mut form = DbConnForm::default();
        assert!(form.to_connection().is_err(), "空名称不合法");
        form.name = "order-mysql".into();
        form.host = "10.0.1.31".into();
        let conn = form.to_connection().unwrap();
        assert_eq!(conn.db_type, DbType::Mysql);
        assert_eq!(conn.port, 3306);
        assert_eq!(conn.user, "root");
        assert_eq!(conn.charset, "utf8mb4");

        form.set_type(DbType::Postgres);
        assert_eq!(form.port, "5432");
        assert_eq!(form.user, "postgres");
        form.set_type(DbType::Sqlite);
        assert_eq!(form.port, "0");
        assert!(form.to_connection().is_err(), "SQLite 需要文件");
        form.file = "C:\\data\\order.db".into();
        assert!(form.to_connection().is_ok());

        form.set_type(DbType::Kafka);
        form.bootstrap = "10.0.1.61:9092".into();
        form.security = "SASL_PLAINTEXT".into();
        assert!(form.password_field_visible());
        assert!(form.user_field_visible());
        form.security = "PLAINTEXT".into();
        assert!(!form.password_field_visible());
    }

    #[test]
    fn form_round_trip_preserves_flags_and_ignores_plain_password() {
        let mut conn = openstark_db::DbConnection::new("db-1", "c", DbType::S3);
        conn.endpoint = "https://s3.example.com".into();
        conn.bucket = "acme".into();
        conn.has_secret = true;
        let mut form = DbConnForm::from_connection(&conn, true);
        assert!(form.had_secret);
        assert!(form.secret_field_visible());
        form.secret = "new-secret".into();
        let parsed = form.to_connection().unwrap();
        assert!(parsed.has_secret);
        // 明文不进连接配置（保存时由凭据管理器单独存储）
        assert_eq!(parsed.access_key, "");
    }
}
