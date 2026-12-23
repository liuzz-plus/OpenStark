//! 任务运行器：按项目类型自动发现 Maven / Gradle / npm 任务，并在 PTY 中执行。

use std::path::{Path, PathBuf};

/// 任务类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskKind {
    /// Maven（`mvn`）。
    Maven,
    /// Gradle（`gradlew` / `gradle`）。
    Gradle,
    /// npm。
    Npm,
}

impl TaskKind {
    /// 显示名。
    pub fn label(&self) -> &'static str {
        match self {
            TaskKind::Maven => "Maven",
            TaskKind::Gradle => "Gradle",
            TaskKind::Npm => "npm",
        }
    }

    /// 可执行文件名。
    pub fn program(&self) -> &'static str {
        match self {
            TaskKind::Maven => "mvn",
            TaskKind::Gradle => {
                if cfg!(target_os = "windows") {
                    "gradlew.bat"
                } else {
                    "./gradlew"
                }
            }
            TaskKind::Npm => "npm",
        }
    }
}

/// 一个可运行任务。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// 显示名（如 `Maven · test`）。
    pub label: String,
    /// 类型。
    pub kind: TaskKind,
    /// 程序与参数。
    pub args: Vec<String>,
    /// 工作目录。
    pub cwd: PathBuf,
    /// 是否来自 `tasks.toml` 运行配置。
    pub custom: bool,
}

impl Task {
    /// 完整命令行（用于显示与复制）。
    pub fn command_line(&self) -> String {
        let mut parts = vec![self.kind.program().to_owned()];
        parts.extend(self.args.iter().cloned());
        parts.join(" ")
    }
}

/// 自定义运行配置（`<data>/config/tasks.toml` 或工作区 `tasks.toml`）。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TaskConfig {
    /// 自定义任务。
    pub tasks: Vec<CustomTask>,
}

/// 一条自定义任务配置。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CustomTask {
    /// 显示名。
    pub name: String,
    /// 类型：maven / gradle / npm / command。
    #[serde(rename = "type")]
    pub kind: String,
    /// 命令与参数（如 `["test", "-DskipTests"]` 或 `["run", "build"]`）。
    pub args: Vec<String>,
    /// 可选工作目录（相对工作区）。
    pub cwd: String,
}

impl TaskConfig {
    /// 从 TOML 文本解析。
    pub fn from_toml(text: &str) -> anyhow::Result<Self> {
        Ok(toml::from_str(text)?)
    }

    /// 读取工作区根目录的 `tasks.toml`（不存在时返回空配置）。
    pub fn load_workspace(root: &Path) -> Self {
        std::fs::read_to_string(root.join("tasks.toml"))
            .ok()
            .and_then(|text| Self::from_toml(&text).ok())
            .unwrap_or_default()
    }

    /// 转为任务列表。
    pub fn to_tasks(&self, root: &Path) -> Vec<Task> {
        let mut tasks = Vec::new();
        for custom in &self.tasks {
            let kind = match custom.kind.to_lowercase().as_str() {
                "maven" | "mvn" => TaskKind::Maven,
                "gradle" => TaskKind::Gradle,
                "npm" => TaskKind::Npm,
                _ => continue,
            };
            if custom.name.trim().is_empty() || custom.args.is_empty() {
                continue;
            }
            let cwd = if custom.cwd.trim().is_empty() {
                root.to_path_buf()
            } else {
                root.join(custom.cwd.trim())
            };
            tasks.push(Task {
                label: format!("{} · {}", custom.name.trim(), custom.args.join(" ")),
                kind,
                args: custom.args.clone(),
                cwd,
                custom: true,
            });
        }
        tasks
    }
}

/// 根据工作区文件自动发现任务。
pub fn discover(root: &Path) -> Vec<Task> {
    let mut tasks = Vec::new();
    if root.join("pom.xml").is_file() {
        for (label, args) in [
            ("编译", vec!["compile"]),
            ("测试", vec!["test"]),
            ("打包", vec!["package"]),
            ("清理", vec!["clean"]),
            ("安装", vec!["install"]),
        ] {
            tasks.push(Task {
                label: format!("Maven · {label}"),
                kind: TaskKind::Maven,
                args: args.into_iter().map(ToOwned::to_owned).collect(),
                cwd: root.to_path_buf(),
                custom: false,
            });
        }
    }
    let has_gradle = root.join("build.gradle").is_file() || root.join("build.gradle.kts").is_file();
    if has_gradle {
        for (label, args) in [
            ("编译", vec!["classes"]),
            ("测试", vec!["test"]),
            ("打包", vec!["build"]),
            ("清理", vec!["clean"]),
        ] {
            tasks.push(Task {
                label: format!("Gradle · {label}"),
                kind: TaskKind::Gradle,
                args: args.into_iter().map(ToOwned::to_owned).collect(),
                cwd: root.to_path_buf(),
                custom: false,
            });
        }
    }
    if root.join("package.json").is_file() {
        let scripts = read_npm_scripts(root);
        if scripts.is_empty() {
            tasks.push(Task {
                label: "npm · install".into(),
                kind: TaskKind::Npm,
                args: vec!["install".into()],
                cwd: root.to_path_buf(),
                custom: false,
            });
        } else {
            for script in scripts {
                tasks.push(Task {
                    label: format!("npm · {script}"),
                    kind: TaskKind::Npm,
                    args: vec!["run".into(), script],
                    cwd: root.to_path_buf(),
                    custom: false,
                });
            }
        }
    }
    tasks.extend(TaskConfig::load_workspace(root).to_tasks(root));
    tasks
}

/// 从 `package.json` 读取 scripts 名称（按文件顺序）。
pub fn read_npm_scripts(root: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(root.join("package.json")) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    value
        .get("scripts")
        .and_then(|scripts| scripts.as_object())
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// 把任务包装为在 shell 中执行的命令行，返回 (程序, 参数)。
///
/// Windows 下通过 `cmd /C` 执行，使 `.bat` / `.cmd` 与 PATH 中的命令都能运行。
pub fn shell_command(task: &Task) -> (String, Vec<String>) {
    if cfg!(target_os = "windows") {
        let mut parts = vec![task.kind.program().to_owned()];
        parts.extend(task.args.iter().cloned());
        let joined = parts.join(" ");
        ("cmd.exe".to_owned(), vec!["/C".to_owned(), joined])
    } else {
        (task.kind.program().to_owned(), task.args.clone())
    }
}

/// 执行任务的工作目录（不存在时回退到根目录）。
pub fn task_cwd(task: &Task, root: &Path) -> PathBuf {
    if task.cwd.is_dir() {
        task.cwd.clone()
    } else {
        root.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::{TaskConfig, TaskKind, discover, shell_command};

    fn fixture(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("openstark-tasks-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn discovers_maven_tasks_from_pom() {
        let dir = fixture("maven");
        std::fs::write(dir.join("pom.xml"), "<project/>").unwrap();
        let tasks = discover(&dir);
        assert!(
            tasks
                .iter()
                .any(|t| t.kind == TaskKind::Maven && t.args == vec!["test"])
        );
        assert!(tasks.iter().all(|t| !t.custom));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discovers_npm_scripts_and_gradle() {
        let dir = fixture("npm");
        std::fs::write(dir.join("build.gradle"), "").unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"scripts":{"dev":"vite","build":"vite build"}}"#,
        )
        .unwrap();
        let tasks = discover(&dir);
        assert!(
            tasks
                .iter()
                .any(|t| t.kind == TaskKind::Gradle && t.args == vec!["build"])
        );
        let npm: Vec<&str> = tasks
            .iter()
            .filter(|t| t.kind == TaskKind::Npm)
            .map(|t| t.args[1].as_str())
            .collect();
        assert!(npm.contains(&"dev"));
        assert!(npm.contains(&"build"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_task_config_is_merged() {
        let dir = fixture("custom");
        std::fs::write(
            dir.join("tasks.toml"),
            r#"
[[tasks]]
name = "运行测试"
type = "maven"
args = ["test", "-DskipITs"]
"#,
        )
        .unwrap();
        std::fs::write(dir.join("pom.xml"), "<project/>").unwrap();
        let tasks = discover(&dir);
        let custom = tasks.iter().find(|t| t.custom).expect("应包含自定义任务");
        assert_eq!(custom.args, vec!["test", "-DskipITs"]);
        assert_eq!(custom.label, "运行测试 · test -DskipITs");

        let parsed = TaskConfig::from_toml(
            r#"
[[tasks]]
name = "lint"
type = "npm"
args = ["run", "lint"]
"#,
        )
        .unwrap();
        assert_eq!(parsed.to_tasks(&dir).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shell_command_wraps_program_and_args() {
        let dir = fixture("shell");
        let task = super::Task {
            label: "Maven · test".into(),
            kind: TaskKind::Maven,
            args: vec!["test".into()],
            cwd: dir.clone(),
            custom: false,
        };
        let (program, args) = shell_command(&task);
        if cfg!(target_os = "windows") {
            assert_eq!(program, "cmd.exe");
            assert_eq!(args, vec!["/C", "mvn test"]);
        } else {
            assert_eq!(program, "mvn");
            assert_eq!(args, vec!["test"]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
