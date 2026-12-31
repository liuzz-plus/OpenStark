//! 数据库连接模型与配置：`<data>/databases/databases.toml`。
//!
//! 覆盖原型 v2 的 12 种类型（MySQL / Oracle / PostgreSQL / Doris / SQLite / DuckDB /
//! Redis / ETCD / S3 / Kafka / RocketMQ / RabbitMQ）的连接参数、分组树与密钥引用。
//! 明文密码 / 密钥不落盘：配置只保存 `hasPassword` / `hasSecret` 标记，凭据经
//! [`SecretStore`]（`keyring`，Windows 凭据管理器）加密存储。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 配置文件格式版本，启动迁移按此递增。
pub const SCHEMA_VERSION: u32 = 1;

/// 数据库模块错误。
#[derive(Debug, Error)]
pub enum DbError {
    /// 配置序列化 / 读写失败。
    #[error("数据库配置读写失败: {0}")]
    Io(#[from] anyhow::Error),
    /// 凭据存取失败。
    #[error("读取系统凭据失败: {0}")]
    Secret(String),
}

/// 数据库类型（12 种）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DbType {
    /// MySQL / MariaDB。
    #[default]
    Mysql,
    /// Oracle（thin 模式）。
    Oracle,
    /// PostgreSQL。
    Postgres,
    /// Apache Doris（MySQL 协议）。
    Doris,
    /// SQLite 文件。
    Sqlite,
    /// DuckDB 文件。
    Duckdb,
    /// Redis。
    Redis,
    /// ETCD。
    Etcd,
    /// S3 兼容对象存储。
    S3,
    /// Apache Kafka。
    Kafka,
    /// RocketMQ。
    Rocketmq,
    /// RabbitMQ。
    Rabbitmq,
}

/// 类型所属大类，用于连接弹层参数区与左侧类型分组。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbKind {
    /// 关系型 / 分析型 SQL。
    Sql,
    /// 键值 / 元数据。
    KeyValue,
    /// 对象存储。
    Object,
    /// 消息队列。
    MessageQueue,
}

/// 连接类型元数据。
#[derive(Debug, Clone, Copy)]
pub struct TypeMeta {
    /// 显示名。
    pub label: &'static str,
    /// 所属大类。
    pub kind: DbKind,
    /// 默认端口（无端口类型为 0）。
    pub port: u16,
    /// 默认用户名（无默认用户为空串）。
    pub user: &'static str,
    /// 是否使用主机 / 端口 / 用户名 / 密码的通用地址区。
    pub addr: bool,
}

/// 连接类型分组顺序（弹层类型下拉与侧栏分组）。
pub const TYPE_GROUPS: [(&str, &[DbType]); 4] = [
    (
        "关系型与分析型",
        &[
            DbType::Mysql,
            DbType::Oracle,
            DbType::Postgres,
            DbType::Doris,
            DbType::Sqlite,
            DbType::Duckdb,
        ],
    ),
    ("键值与元数据", &[DbType::Redis, DbType::Etcd]),
    ("对象存储", &[DbType::S3]),
    (
        "消息队列",
        &[DbType::Kafka, DbType::Rocketmq, DbType::Rabbitmq],
    ),
];

impl DbType {
    /// 全部类型（固定顺序）。
    pub const ALL: [DbType; 12] = [
        DbType::Mysql,
        DbType::Oracle,
        DbType::Postgres,
        DbType::Doris,
        DbType::Sqlite,
        DbType::Duckdb,
        DbType::Redis,
        DbType::Etcd,
        DbType::S3,
        DbType::Kafka,
        DbType::Rocketmq,
        DbType::Rabbitmq,
    ];

    /// 类型元数据。
    pub fn meta(self) -> TypeMeta {
        const SQL: DbKind = DbKind::Sql;
        const KV: DbKind = DbKind::KeyValue;
        match self {
            DbType::Mysql => TypeMeta {
                label: "MySQL",
                kind: SQL,
                port: 3306,
                user: "root",
                addr: true,
            },
            DbType::Oracle => TypeMeta {
                label: "Oracle",
                kind: SQL,
                port: 1521,
                user: "system",
                addr: true,
            },
            DbType::Postgres => TypeMeta {
                label: "PostgreSQL",
                kind: SQL,
                port: 5432,
                user: "postgres",
                addr: true,
            },
            DbType::Doris => TypeMeta {
                label: "Doris",
                kind: SQL,
                port: 9030,
                user: "root",
                addr: true,
            },
            DbType::Sqlite => TypeMeta {
                label: "SQLite",
                kind: SQL,
                port: 0,
                user: "",
                addr: false,
            },
            DbType::Duckdb => TypeMeta {
                label: "DuckDB",
                kind: SQL,
                port: 0,
                user: "",
                addr: false,
            },
            DbType::Redis => TypeMeta {
                label: "Redis",
                kind: KV,
                port: 6379,
                user: "",
                addr: true,
            },
            DbType::Etcd => TypeMeta {
                label: "ETCD",
                kind: KV,
                port: 2379,
                user: "",
                addr: false,
            },
            DbType::S3 => TypeMeta {
                label: "S3",
                kind: DbKind::Object,
                port: 0,
                user: "",
                addr: false,
            },
            DbType::Kafka => TypeMeta {
                label: "Kafka",
                kind: DbKind::MessageQueue,
                port: 9092,
                user: "",
                addr: false,
            },
            DbType::Rocketmq => TypeMeta {
                label: "RocketMQ",
                kind: DbKind::MessageQueue,
                port: 9876,
                user: "",
                addr: false,
            },
            DbType::Rabbitmq => TypeMeta {
                label: "RabbitMQ",
                kind: DbKind::MessageQueue,
                port: 5672,
                user: "guest",
                addr: true,
            },
        }
    }

    /// 显示名。
    pub fn label(self) -> &'static str {
        self.meta().label
    }

    /// 所属大类。
    pub fn kind(self) -> DbKind {
        self.meta().kind
    }

    /// 默认端口。
    pub fn default_port(self) -> u16 {
        self.meta().port
    }

    /// 默认用户名。
    pub fn default_user(self) -> &'static str {
        self.meta().user
    }

    /// 是否使用通用地址区（主机 / 端口 / 用户名 / 密码）。
    pub fn uses_addr(self) -> bool {
        self.meta().addr
    }

    /// 是否文件型数据库（SQLite / DuckDB）。
    pub fn is_file(self) -> bool {
        matches!(self, DbType::Sqlite | DbType::Duckdb)
    }

    /// 是否内存库打开时不需要密码。
    pub fn is_sql(self) -> bool {
        self.kind() == DbKind::Sql
    }
}

/// 连接分组（多级嵌套）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnGroup {
    /// 唯一标识。
    pub id: String,
    /// 显示名称。
    pub name: String,
    /// 父分组标识（空串表示顶层）。
    #[serde(default)]
    pub parent_id: String,
}

/// 一条数据库连接配置（不含明文密码 / 密钥）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DbConnection {
    /// 唯一标识。
    pub id: String,
    /// 所属分组标识（空串表示未分组）。
    #[serde(default)]
    pub group_id: String,
    /// 显示名称。
    pub name: String,
    /// 连接类型。
    #[serde(rename = "type")]
    pub db_type: DbType,
    /// 主机 / IP（通用地址类）。
    pub host: String,
    /// 端口（0 使用类型默认端口）。
    pub port: u16,
    /// 用户名。
    pub user: String,
    /// 是否已保存密码（密码本体在密钥存储中）。
    pub has_password: bool,
    /// 连接超时（秒）。
    pub timeout: u32,
    /// 备注。
    pub note: String,

    // ---- SQL 类参数 ----
    /// MySQL / Doris / PostgreSQL 数据库名。
    pub database: String,
    /// MySQL / Doris 字符集（utf8mb4 / utf8 / gbk / latin1）。
    pub charset: String,
    /// MySQL / PostgreSQL SSL 模式（disable / prefer / require）。
    pub ssl: String,
    /// PostgreSQL Schema。
    pub schema: String,
    /// Oracle 连接方式（service / sid）。
    pub connect_type: String,
    /// Oracle 服务名。
    pub service_name: String,
    /// Oracle SID。
    pub sid: String,
    /// Oracle 角色（normal / sysdba / sysoper）。
    pub role: String,
    /// SQLite / DuckDB 文件路径。
    pub file: String,
    /// 文件型数据库是否只读打开。
    pub readonly: bool,

    // ---- Redis / ETCD ----
    /// Redis / ETCD 认证方式（none / password / username）。
    pub auth: String,
    /// Redis DB 索引。
    pub db_index: i32,
    /// Redis / ETCD 是否启用 TLS。
    pub tls: bool,
    /// ETCD Endpoints（逗号分隔）。
    pub endpoints: String,

    // ---- S3 ----
    /// S3 Endpoint。
    pub endpoint: String,
    /// S3 Region。
    pub region: String,
    /// S3 Bucket。
    pub bucket: String,
    /// S3 Access Key（非秘密）。
    pub access_key: String,
    /// 是否已保存 Secret Key / Secret（在密钥存储中）。
    pub has_secret: bool,
    /// S3 是否使用 path-style。
    pub path_style: bool,

    // ---- Kafka / RocketMQ / RabbitMQ ----
    /// Kafka Bootstrap 服务器列表。
    pub bootstrap: String,
    /// Kafka 安全协议（PLAINTEXT / SSL / SASL_PLAINTEXT / SASL_SSL）。
    pub security: String,
    /// Kafka SASL 机制（PLAIN / SCRAM-SHA-256 / SCRAM-SHA-512）。
    pub sasl_mechanism: String,
    /// RocketMQ NameServer。
    pub nameserver: String,
    /// RabbitMQ Virtual Host。
    pub vhost: String,
}

impl Default for DbConnection {
    fn default() -> Self {
        Self {
            id: String::new(),
            group_id: String::new(),
            name: String::new(),
            db_type: DbType::Mysql,
            host: String::new(),
            port: 0,
            user: String::new(),
            has_password: false,
            timeout: 10,
            note: String::new(),
            database: String::new(),
            charset: "utf8mb4".into(),
            ssl: "prefer".into(),
            schema: "public".into(),
            connect_type: "service".into(),
            service_name: String::new(),
            sid: String::new(),
            role: "normal".into(),
            file: String::new(),
            readonly: false,
            auth: "password".into(),
            db_index: 0,
            tls: false,
            endpoints: String::new(),
            endpoint: String::new(),
            region: String::new(),
            bucket: String::new(),
            access_key: String::new(),
            has_secret: false,
            path_style: false,
            bootstrap: String::new(),
            security: "PLAINTEXT".into(),
            sasl_mechanism: "PLAIN".into(),
            nameserver: String::new(),
            vhost: "/".into(),
        }
    }
}

impl DbConnection {
    /// 新建连接（自动补全 id 与默认用户 / 端口）。
    pub fn new(id: impl Into<String>, name: impl Into<String>, db_type: DbType) -> Self {
        let mut conn = Self {
            id: id.into(),
            name: name.into(),
            db_type,
            ..Self::default()
        };
        conn.port = db_type.default_port();
        conn.user = db_type.default_user().to_owned();
        if db_type == DbType::Etcd {
            conn.auth = "none".into();
        }
        if db_type == DbType::Redis {
            conn.auth = "password".into();
        }
        conn
    }

    /// 有效端口（0 回退类型默认端口）。
    pub fn effective_port(&self) -> u16 {
        if self.port != 0 {
            self.port
        } else {
            self.db_type.default_port()
        }
    }

    /// 标签页与侧栏显示的主机标识（`类型@主机` 中的主机部分）。
    pub fn hostish(&self) -> String {
        let file_name = |p: &str| {
            p.replace('\\', "/")
                .rsplit('/')
                .find(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_default()
        };
        match self.db_type {
            DbType::Sqlite | DbType::Duckdb => {
                let name = file_name(&self.file);
                if name.is_empty() {
                    if self.db_type == DbType::Sqlite {
                        "local.db".into()
                    } else {
                        "local.duckdb".into()
                    }
                } else {
                    name
                }
            }
            DbType::Etcd => first_host(&self.endpoints).unwrap_or_else(|| "localhost".into()),
            DbType::S3 => {
                if !self.bucket.is_empty() {
                    self.bucket.clone()
                } else {
                    first_host(&self.endpoint).unwrap_or_else(|| "s3".into())
                }
            }
            DbType::Kafka => first_host(&self.bootstrap).unwrap_or_else(|| "localhost".into()),
            DbType::Rocketmq => first_host(&self.nameserver).unwrap_or_else(|| "localhost".into()),
            _ => {
                if self.host.is_empty() {
                    "localhost".into()
                } else {
                    self.host.clone()
                }
            }
        }
    }

    /// 标签页名称：`类型@主机`。
    pub fn tab_label(&self) -> String {
        format!("{}@{}", self.db_type.label().to_lowercase(), self.hostish())
    }

    /// 侧栏副标题（类型 + 地址）。
    pub fn addr_text(&self) -> String {
        match self.db_type {
            DbType::Sqlite | DbType::Duckdb => {
                let name = if self.file.is_empty() {
                    "未选择文件".to_owned()
                } else {
                    self.file
                        .replace('\\', "/")
                        .rsplit('/')
                        .find(|s| !s.is_empty())
                        .unwrap_or(&self.file)
                        .to_owned()
                };
                format!("{} · {}", self.db_type.label(), name)
            }
            DbType::Etcd => format!(
                "{} · {}",
                self.db_type.label(),
                if self.endpoints.is_empty() {
                    "未填写地址".to_owned()
                } else {
                    self.endpoints.clone()
                }
            ),
            DbType::S3 => format!(
                "{} · {}",
                self.db_type.label(),
                if self.endpoint.is_empty() && self.bucket.is_empty() {
                    "未填写 Endpoint".to_owned()
                } else if !self.endpoint.is_empty() {
                    self.endpoint.clone()
                } else {
                    self.bucket.clone()
                }
            ),
            DbType::Kafka => format!(
                "{} · {}",
                self.db_type.label(),
                if self.bootstrap.is_empty() {
                    "未填写地址".to_owned()
                } else {
                    self.bootstrap.clone()
                }
            ),
            DbType::Rocketmq => format!(
                "{} · {}",
                self.db_type.label(),
                if self.nameserver.is_empty() {
                    "未填写地址".to_owned()
                } else {
                    self.nameserver.clone()
                }
            ),
            _ => format!(
                "{} · {}:{}",
                self.db_type.label(),
                if self.host.is_empty() {
                    "localhost"
                } else {
                    &self.host
                },
                self.effective_port()
            ),
        }
    }
}

/// 取逗号列表或 URL 中的第一个主机（去掉协议与路径）。
fn first_host(raw: &str) -> Option<String> {
    let first = raw.split(',').next()?.trim();
    if first.is_empty() {
        return None;
    }
    let without_scheme = match first.find("://") {
        Some(pos) => &first[pos + 3..],
        None => first,
    };
    let host_port = without_scheme.split('/').next().unwrap_or(without_scheme);
    Some(host_port.split(':').next().unwrap_or(host_port).to_owned())
}

/// 凭据存储抽象：测试使用内存实现，应用使用 Windows 凭据管理器。
pub trait SecretStore: Send + Sync {
    /// 读取凭据；不存在返回 `Ok(None)`。
    fn get(&self, key: &str) -> Result<Option<String>, DbError>;
    /// 写入（或覆盖）凭据。
    fn set(&self, key: &str, value: &str) -> Result<(), DbError>;
    /// 删除凭据（不存在忽略）。
    fn delete(&self, key: &str) -> Result<(), DbError>;
}

/// 密钥索引入口。
fn secret_service() -> &'static str {
    "OpenStark"
}

/// 凭据键格式：`<连接 id>/<字段>`。
pub fn secret_key(connection_id: &str, field: &str) -> String {
    format!("db/{connection_id}/{field}")
}

/// 内存凭据存储（单元测试与无系统凭据环境使用）。
#[derive(Debug, Default)]
pub struct MemorySecretStore {
    values: std::sync::Mutex<HashMap<String, String>>,
}

impl SecretStore for MemorySecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, DbError> {
        Ok(self
            .values
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .get(key)
            .cloned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), DbError> {
        self.values
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), DbError> {
        self.values
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .remove(key);
        Ok(())
    }
}

/// Windows 凭据管理器存储（`keyring`）。
pub struct KeyringSecretStore;

impl KeyringSecretStore {
    fn entry(key: &str) -> Result<keyring::Entry, DbError> {
        keyring::Entry::new(secret_service(), key).map_err(|err| DbError::Secret(err.to_string()))
    }
}

impl SecretStore for KeyringSecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, DbError> {
        let entry = Self::entry(key)?;
        match entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(DbError::Secret(err.to_string())),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), DbError> {
        Self::entry(key)?
            .set_password(value)
            .map_err(|err| DbError::Secret(err.to_string()))
    }

    fn delete(&self, key: &str) -> Result<(), DbError> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(DbError::Secret(err.to_string())),
        }
    }
}

/// 数据库连接配置文件（`<data>/databases/databases.toml`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DbConfig {
    /// 格式版本。
    pub schema_version: u32,
    /// 分组列表（按顺序显示）。
    pub groups: Vec<ConnGroup>,
    /// 连接列表（按顺序显示）。
    pub list: Vec<DbConnection>,
}

impl Default for DbConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            groups: Vec::new(),
            list: Vec::new(),
        }
    }
}

impl DbConfig {
    /// 配置文件路径：`<data>/databases/databases.toml`。
    pub fn config_path(data_dir: &Path) -> PathBuf {
        data_dir.join("databases").join("databases.toml")
    }

    /// 从数据目录加载；缺失或损坏时返回默认配置。
    pub fn load(data_dir: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(Self::config_path(data_dir)) else {
            return Self::default();
        };
        match toml::from_str::<DbConfig>(&text) {
            Ok(mut config) => {
                config.migrate();
                config
            }
            Err(err) => {
                tracing::warn!(error = %err, "数据库配置解析失败，按空配置启动");
                Self::default()
            }
        }
    }

    /// 保存到数据目录（先写临时文件再改名，避免半截文件）。
    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        let path = Self::config_path(data_dir);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// 启动迁移（当前版本 1：缺省字段由 serde 默认值补齐，仅修正版本号）。
    pub fn migrate(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = SCHEMA_VERSION;
        }
        // 过滤引用不存在分组的连接归属错误：保留连接，视为未分组。
        let ids: std::collections::HashSet<&str> =
            self.groups.iter().map(|g| g.id.as_str()).collect();
        let group_ids: Vec<String> = self.groups.iter().map(|g| g.id.clone()).collect();
        let mut next_id = self.list.len() + 1;
        for conn in &mut self.list {
            if !conn.group_id.is_empty() && !ids.contains(conn.group_id.as_str()) {
                conn.group_id.clear();
            }
            if conn.id.is_empty() {
                conn.id = format!("db-{next_id}");
                next_id += 1;
            }
        }
        // 父分组不存在时提升为顶层。
        for group in &mut self.groups {
            if !group.parent_id.is_empty() && !group_ids.contains(&group.parent_id) {
                group.parent_id.clear();
            }
        }
    }

    /// 查找连接。
    pub fn connection(&self, id: &str) -> Option<&DbConnection> {
        self.list.iter().find(|c| c.id == id)
    }

    /// 查找连接（可变）。
    pub fn connection_mut(&mut self, id: &str) -> Option<&mut DbConnection> {
        self.list.iter_mut().find(|c| c.id == id)
    }

    /// 查找分组。
    pub fn group(&self, id: &str) -> Option<&ConnGroup> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// 新增或更新连接（按 id 匹配）；返回被保存的 id。
    pub fn upsert_connection(&mut self, mut conn: DbConnection) -> String {
        if conn.id.is_empty() {
            conn.id = self.next_connection_id();
        }
        if let Some(existing) = self.list.iter_mut().find(|c| c.id == conn.id) {
            *existing = conn.clone();
        } else {
            self.list.push(conn.clone());
        }
        conn.id
    }

    /// 删除连接；返回是否确实删除。
    pub fn remove_connection(&mut self, id: &str) -> bool {
        let before = self.list.len();
        self.list.retain(|c| c.id != id);
        self.list.len() != before
    }

    /// 复制连接（生成新 id 与「副本」名称），返回新 id。
    pub fn duplicate_connection(&mut self, id: &str) -> Option<String> {
        let source = self.connection(id)?.clone();
        let new_id = self.next_connection_id();
        let mut copy = DbConnection {
            id: new_id.clone(),
            name: format!("{} 副本", source.name),
            ..source
        };
        copy.id = new_id.clone();
        self.list.push(copy);
        Some(new_id)
    }

    /// 下一个可用连接 id（`db-<n>`）。
    pub fn next_connection_id(&self) -> String {
        let mut max = 0u64;
        for conn in &self.list {
            if let Some(n) = conn
                .id
                .strip_prefix("db-")
                .and_then(|s| s.parse::<u64>().ok())
            {
                max = max.max(n);
            }
        }
        format!("db-{}", max + 1)
    }

    /// 下一个可用分组 id（`dg-<n>`）。
    pub fn next_group_id(&self) -> String {
        let mut max = 0u64;
        for group in &self.groups {
            if let Some(n) = group
                .id
                .strip_prefix("dg-")
                .and_then(|s| s.parse::<u64>().ok())
            {
                max = max.max(n);
            }
        }
        format!("dg-{}", max + 1)
    }

    /// 新增分组（`parent_id` 为空表示顶层）。
    pub fn add_group(&mut self, name: impl Into<String>, parent_id: impl Into<String>) -> String {
        let id = self.next_group_id();
        self.groups.push(ConnGroup {
            id: id.clone(),
            name: name.into(),
            parent_id: parent_id.into(),
        });
        id
    }

    /// 重命名分组。
    pub fn rename_group(&mut self, id: &str, name: impl Into<String>) -> bool {
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
            group.name = name.into();
            true
        } else {
            false
        }
    }

    /// 删除分组：其直接连接移至父分组；子分组提升到父分组层级。
    pub fn remove_group(&mut self, id: &str) -> bool {
        let Some(group) = self.group(id).cloned() else {
            return false;
        };
        for conn in &mut self.list {
            if conn.group_id == id {
                conn.group_id = group.parent_id.clone();
            }
        }
        for child in &mut self.groups {
            if child.parent_id == id {
                child.parent_id = group.parent_id.clone();
            }
        }
        self.groups.retain(|g| g.id != id);
        true
    }

    /// 连接分组路径（`父 / 子`）。
    pub fn group_path(&self, id: &str) -> String {
        let mut parts = Vec::new();
        let mut current = self.group(id);
        let mut guard = 0;
        while let Some(group) = current {
            if guard > self.groups.len() {
                break;
            }
            parts.push(group.name.clone());
            current = if group.parent_id.is_empty() {
                None
            } else {
                self.group(&group.parent_id)
            };
            guard += 1;
        }
        parts.reverse();
        parts.join(" / ")
    }

    /// 按名称过滤连接（名称 / 类型 / 主机 / 用户 / 数据库 / 文件 / 地址 / 备注 / 分组）。
    pub fn filter(&self, query: &str) -> Vec<&DbConnection> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.list.iter().collect();
        }
        self.list
            .iter()
            .filter(|conn| {
                let haystack = [
                    conn.name.clone(),
                    conn.db_type.label().to_lowercase(),
                    conn.host.clone(),
                    conn.user.clone(),
                    conn.database.clone(),
                    conn.file.clone(),
                    conn.endpoints.clone(),
                    conn.bootstrap.clone(),
                    conn.nameserver.clone(),
                    conn.bucket.clone(),
                    conn.note.clone(),
                    conn.addr_text(),
                    self.group(&conn.group_id)
                        .map(|g| g.name.clone())
                        .unwrap_or_default(),
                ]
                .join(" ")
                .to_lowercase();
                haystack.contains(&q)
            })
            .collect()
    }
}

/// 密钥字段名。
pub const SECRET_PASSWORD: &str = "password";
/// S3 / RocketMQ Secret Key 字段名。
pub const SECRET_KEY: &str = "secret";

/// 凭据管理：按连接 id 读写密码与密钥，并同步配置上的 `has_*` 标记。
pub struct CredentialManager<'a> {
    store: &'a dyn SecretStore,
}

impl<'a> CredentialManager<'a> {
    /// 使用给定凭据存储创建管理器。
    pub fn new(store: &'a dyn SecretStore) -> Self {
        Self { store }
    }

    /// 保存密码；空字符串表示保持原有密码不变，传 `clear = true` 时删除。
    pub fn set_password(
        &self,
        conn: &mut DbConnection,
        value: &str,
        clear: bool,
    ) -> Result<(), DbError> {
        let key = secret_key(&conn.id, SECRET_PASSWORD);
        if clear {
            self.store.delete(&key)?;
            conn.has_password = false;
        } else if !value.is_empty() {
            self.store.set(&key, value)?;
            conn.has_password = true;
        }
        Ok(())
    }

    /// 保存 Secret Key（S3 / RocketMQ）；空字符串保持原值，`clear` 为真时删除。
    pub fn set_secret(
        &self,
        conn: &mut DbConnection,
        value: &str,
        clear: bool,
    ) -> Result<(), DbError> {
        let key = secret_key(&conn.id, SECRET_KEY);
        if clear {
            self.store.delete(&key)?;
            conn.has_secret = false;
        } else if !value.is_empty() {
            self.store.set(&key, value)?;
            conn.has_secret = true;
        }
        Ok(())
    }

    /// 读取密码；未保存返回 `None`。
    pub fn password(&self, conn: &DbConnection) -> Result<Option<String>, DbError> {
        if !conn.has_password {
            return Ok(None);
        }
        self.store.get(&secret_key(&conn.id, SECRET_PASSWORD))
    }

    /// 读取 Secret Key；未保存返回 `None`。
    pub fn secret(&self, conn: &DbConnection) -> Result<Option<String>, DbError> {
        if !conn.has_secret {
            return Ok(None);
        }
        self.store.get(&secret_key(&conn.id, SECRET_KEY))
    }

    /// 删除连接的全部凭据（删除连接时调用）。
    pub fn delete_all(&self, conn: &DbConnection) -> Result<(), DbError> {
        self.store.delete(&secret_key(&conn.id, SECRET_PASSWORD))?;
        self.store.delete(&secret_key(&conn.id, SECRET_KEY))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ConnGroup, CredentialManager, DbConfig, DbConnection, DbType, MemorySecretStore,
        SCHEMA_VERSION, SecretStore, secret_key,
    };
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openstark-db-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn types_have_expected_metadata() {
        assert_eq!(DbType::ALL.len(), 12);
        assert_eq!(DbType::Mysql.default_port(), 3306);
        assert_eq!(DbType::Oracle.default_port(), 1521);
        assert_eq!(DbType::Postgres.default_user(), "postgres");
        assert_eq!(DbType::Redis.default_port(), 6379);
        assert_eq!(DbType::Rabbitmq.default_user(), "guest");
        assert!(DbType::Sqlite.is_file());
        assert!(!DbType::Etcd.uses_addr());
        assert_eq!(DbType::Doris.kind(), super::DbKind::Sql);
    }

    #[test]
    fn tab_label_and_address_follow_type() {
        let mysql = DbConnection::new("db-1", "order-mysql", DbType::Mysql);
        assert_eq!(mysql.tab_label(), "mysql@localhost");
        assert_eq!(mysql.addr_text(), "MySQL · localhost:3306");
        let mut sqlite = DbConnection::new("db-2", "local", DbType::Sqlite);
        sqlite.file = "C:\\work\\order.db".into();
        assert_eq!(sqlite.hostish(), "order.db");
        assert_eq!(sqlite.tab_label(), "sqlite@order.db");
        let mut etcd = DbConnection::new("db-3", "etcd", DbType::Etcd);
        etcd.endpoints = "http://10.0.1.81:2379, http://10.0.1.82:2379".into();
        assert_eq!(etcd.hostish(), "10.0.1.81");
        let mut s3 = DbConnection::new("db-4", "assets", DbType::S3);
        s3.bucket = "acme".into();
        assert_eq!(s3.hostish(), "acme");
        let kafka = DbConnection::new("db-5", "events", DbType::Kafka);
        assert_eq!(kafka.hostish(), "localhost");
    }

    #[test]
    fn config_round_trips_with_schema_version() {
        let dir = temp_dir("roundtrip");
        let mut config = DbConfig::default();
        let prod = config.add_group("生产环境", "");
        let order = config.add_group("订单服务", prod.clone());
        let mut conn = DbConnection::new("", "order-mysql", DbType::Mysql);
        conn.group_id = order.clone();
        conn.host = "10.0.1.31".into();
        conn.port = 3306;
        conn.user = "order".into();
        conn.has_password = true;
        let id = config.upsert_connection(conn);
        config.save(&dir).unwrap();

        let loaded = DbConfig::load(&dir);
        assert_eq!(loaded.schema_version, SCHEMA_VERSION);
        assert_eq!(loaded.groups.len(), 2);
        assert_eq!(loaded.connection(&id).unwrap().name, "order-mysql");
        assert_eq!(loaded.connection(&id).unwrap().host, "10.0.1.31");
        assert!(loaded.connection(&id).unwrap().has_password);
        assert_eq!(loaded.group_path(&order), "生产环境 / 订单服务");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_or_corrupt_config_falls_back_to_default() {
        let dir = temp_dir("corrupt");
        assert_eq!(DbConfig::load(&dir).list.len(), 0);
        std::fs::create_dir_all(dir.join("databases")).unwrap();
        std::fs::write(DbConfig::config_path(&dir), "not = [valid").unwrap();
        assert_eq!(DbConfig::load(&dir).schema_version, SCHEMA_VERSION);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_repairs_dangling_groups_and_missing_ids() {
        let mut config = DbConfig {
            schema_version: 0,
            groups: vec![ConnGroup {
                id: "dg-1".into(),
                name: "A".into(),
                parent_id: "missing".into(),
            }],
            list: vec![DbConnection {
                id: String::new(),
                group_id: "missing".into(),
                name: "c".into(),
                ..Default::default()
            }],
        };
        config.migrate();
        assert_eq!(config.schema_version, SCHEMA_VERSION);
        assert!(config.groups[0].parent_id.is_empty());
        assert!(config.list[0].group_id.is_empty());
        assert!(!config.list[0].id.is_empty());
    }

    #[test]
    fn group_and_connection_lifecycle() {
        let mut config = DbConfig::default();
        let root = config.add_group("生产", "");
        let child = config.add_group("订单", root.clone());
        let mut conn = DbConnection::new("", "c1", DbType::Postgres);
        conn.group_id = child.clone();
        let id = config.upsert_connection(conn);
        assert_eq!(config.groups.len(), 2);

        let dup = config.duplicate_connection(&id).unwrap();
        assert_eq!(config.connection(&dup).unwrap().name, "c1 副本");
        assert_ne!(dup, id);

        config.rename_group(&child, "订单库");
        assert_eq!(config.group(&child).unwrap().name, "订单库");

        // 删除子分组：连接与子分组提升到父分组
        assert!(config.remove_group(&child));
        assert_eq!(config.connection(&id).unwrap().group_id, root);
        assert!(config.remove_connection(&id));
        assert!(config.connection(&id).is_none());
    }

    #[test]
    fn filter_matches_name_type_host_and_group() {
        let mut config = DbConfig::default();
        let group = config.add_group("测试环境", "");
        let mut conn = DbConnection::new("db-1", "stage-pg", DbType::Postgres);
        conn.group_id = group;
        conn.host = "10.0.8.10".into();
        let id = config.upsert_connection(conn);
        let _ = id;
        config.upsert_connection(DbConnection::new("db-2", "cache", DbType::Redis));
        assert_eq!(config.filter("stage").len(), 1);
        assert_eq!(config.filter("postgres").len(), 1);
        assert_eq!(config.filter("测试环境").len(), 1);
        assert_eq!(config.filter("10.0.8").len(), 1);
        assert_eq!(config.filter("").len(), 2);
        assert_eq!(config.filter("不存在").len(), 0);
    }

    #[test]
    fn credentials_are_stored_separately_from_config() {
        let store = MemorySecretStore::default();
        let creds = CredentialManager::new(&store);
        let mut conn = DbConnection::new("db-7", "c", DbType::Mysql);
        creds.set_password(&mut conn, "s3cret", false).unwrap();
        assert!(conn.has_password);
        assert_eq!(creds.password(&conn).unwrap().as_deref(), Some("s3cret"));
        // 明文密码不进入序列化配置
        let text = toml::to_string(&conn).unwrap();
        assert!(!text.contains("s3cret"));

        creds.set_secret(&mut conn, "secret-key", false).unwrap();
        assert!(conn.has_secret);
        assert_eq!(creds.secret(&conn).unwrap().as_deref(), Some("secret-key"));

        // 空值保持原密码；clear 删除
        creds.set_password(&mut conn, "", false).unwrap();
        assert!(conn.has_password);
        assert_eq!(creds.password(&conn).unwrap().as_deref(), Some("s3cret"));
        creds.set_password(&mut conn, "", true).unwrap();
        assert!(!conn.has_password);
        assert!(creds.password(&conn).unwrap().is_none());

        creds.delete_all(&conn).unwrap();
        assert!(store.get(&secret_key("db-7", "secret")).unwrap().is_none());
    }
}
