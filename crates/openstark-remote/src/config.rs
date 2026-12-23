//! 远端连接配置：`<data>/config/remote.toml`。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 连接类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RemoteKind {
    /// SSH 远程主机。
    #[default]
    Ssh,
    /// 本地 WSL 发行版。
    Wsl,
}

impl RemoteKind {
    /// 显示名。
    pub fn label(self) -> &'static str {
        match self {
            RemoteKind::Ssh => "SSH",
            RemoteKind::Wsl => "WSL",
        }
    }
}

/// 一条远端连接配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteConnection {
    /// 显示名称。
    pub name: String,
    /// 连接类型。
    pub kind: RemoteKind,
    /// 名称分组（如「生产环境」「测试环境」「本地 WSL」）。
    #[serde(default = "default_group")]
    pub group: String,
    /// SSH：`user@host` 或 `host`；WSL：发行版名称（空表示默认发行版）。
    #[serde(default)]
    pub host: String,
    /// 远端工作区根目录。
    #[serde(default)]
    pub path: String,
    /// SSH 端口（0 表示默认 22）。
    #[serde(default)]
    pub port: u16,
    /// SSH 私钥文件路径（空表示使用 ssh 默认密钥/agent）。
    #[serde(default)]
    pub identity: String,
}

fn default_group() -> String {
    "连接".into()
}

impl RemoteConnection {
    /// 构造 SSH 连接。
    pub fn ssh(name: impl Into<String>, host: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: RemoteKind::Ssh,
            group: "SSH".into(),
            host: host.into(),
            path: path.into(),
            port: 0,
            identity: String::new(),
        }
    }

    /// 构造 WSL 连接。
    pub fn wsl(
        name: impl Into<String>,
        distro: impl Into<String>,
        path: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            kind: RemoteKind::Wsl,
            group: "本地 WSL".into(),
            host: distro.into(),
            path: path.into(),
            port: 0,
            identity: String::new(),
        }
    }

    /// 状态栏显示的远端标识。
    pub fn label_with_project(&self) -> String {
        let project = Path::new(&self.path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "远端".into());
        match self.kind {
            RemoteKind::Ssh => format!("SSH {} · {project}", self.host),
            RemoteKind::Wsl => format!("WSL {} · {project}", self.host),
        }
    }
}

/// 远端连接配置文件。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoteConfig {
    /// 已保存连接。
    pub connections: Vec<RemoteConnection>,
}

impl RemoteConfig {
    /// 配置路径：`<data>/config/remote.toml`。
    pub fn config_path(data_dir: &Path) -> PathBuf {
        data_dir.join("config").join("remote.toml")
    }

    /// 从数据目录加载。
    pub fn load(data_dir: &Path) -> Self {
        std::fs::read_to_string(Self::config_path(data_dir))
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// 保存到数据目录。
    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        let path = Self::config_path(data_dir);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, toml::to_string_pretty(self)?)?;
        Ok(())
    }

    /// 按分组返回连接（保持原有组顺序）。
    pub fn grouped(&self) -> Vec<(String, Vec<&RemoteConnection>)> {
        let mut groups: Vec<(String, Vec<&RemoteConnection>)> = Vec::new();
        for connection in &self.connections {
            if let Some((_, items)) = groups
                .iter_mut()
                .find(|(name, _)| *name == connection.group)
            {
                items.push(connection);
            } else {
                groups.push((connection.group.clone(), vec![connection]));
            }
        }
        groups
    }

    /// 新增或更新连接（按名称匹配）。
    pub fn upsert(&mut self, connection: RemoteConnection) {
        if let Some(existing) = self
            .connections
            .iter_mut()
            .find(|item| item.name == connection.name)
        {
            *existing = connection;
        } else {
            self.connections.push(connection);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RemoteConfig, RemoteConnection, RemoteKind};

    #[test]
    fn round_trips_connections_and_groups() {
        let dir = std::env::temp_dir().join(format!("openstark-remote-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut config = RemoteConfig::default();
        let mut ssh = RemoteConnection::ssh("prod", "deploy@10.0.0.5", "/srv/app");
        ssh.group = "生产环境".into();
        config.upsert(ssh);
        config.upsert(RemoteConnection::wsl(
            "Ubuntu 项目",
            "Ubuntu-22.04",
            "/home/me/app",
        ));
        config.save(&dir).unwrap();

        let loaded = RemoteConfig::load(&dir);
        assert_eq!(loaded.connections.len(), 2);
        let groups = loaded.grouped();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "生产环境");
        assert_eq!(loaded.connections[0].kind, RemoteKind::Ssh);
        assert_eq!(
            loaded.connections[1].label_with_project(),
            "WSL Ubuntu-22.04 · app"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
