//! 远端连接流程：版本校验、WSL 本地 /mnt agent 优先、必要时上传后再连接。

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, anyhow};

use crate::client::{RemoteAgent, RemoteHandle, RemoteWorkspace};
use crate::config::{RemoteConnection, RemoteKind};
use crate::deploy::{local_agent_path, run_ssh, run_wsl, upload_agent};
use crate::protocol::version_string;

/// 把 Windows 路径转换为 WSL `/mnt/<drive>/...` 路径。
pub fn windows_to_wsl_path(path: &Path) -> Option<String> {
    let text = path.to_string_lossy().replace('\\', "/");
    let bytes = text.as_bytes();
    if bytes.len() < 2 || bytes[1] != b':' {
        return None;
    }
    let drive = (bytes[0] as char).to_ascii_lowercase();
    let rest = text[2..].trim_start_matches('/');
    Some(format!("/mnt/{drive}/{rest}"))
}

/// 解析本地 agent 二进制路径（安装目录 `bin/OpenStark.exe` 同级或 `bin/` 下）。
pub fn find_local_agent() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("无法获取当前可执行文件路径")?;
    let exe_dir = exe.parent().unwrap_or_else(|| Path::new("."));
    let path = local_agent_path(exe_dir);
    if path.is_file() {
        Ok(path)
    } else {
        Err(anyhow!("未找到本地 openstark-agent: {}", path.display()))
    }
}

/// 远端执行器：在目标环境运行 shell 命令并返回 stdout。
fn run_remote_command(
    connection: &RemoteConnection,
    script: &str,
    stdin: Option<&[u8]>,
) -> Result<String> {
    match connection.kind {
        RemoteKind::Wsl => run_wsl(&connection.host, script, stdin),
        RemoteKind::Ssh => run_ssh(
            &connection.host,
            connection.port,
            &connection.identity,
            script,
            stdin,
        ),
    }
}

/// 确认 agent 就绪（版本一致，不存在或版本不符则上传），并返回启动命令。
///
/// - WSL：优先使用 `/mnt/<drive>/...` 路径下的本地安装目录 agent（零上传）；
///   版本不一致或不可达时上传到 `~/.openstark/bin/openstark-agent`。
/// - SSH：校验 `~/.openstark/bin/openstark-agent --version`，缺失或版本不符时上传。
pub fn prepare_agent(connection: &RemoteConnection) -> Result<String> {
    let expected = version_string();
    let target = expected.clone();
    let mut candidates: Vec<String> = Vec::new();

    match connection.kind {
        RemoteKind::Wsl => {
            if let Ok(local) = find_local_agent()
                && let Some(wsl_path) = windows_to_wsl_path(&local)
            {
                candidates.push(format!("'{}'", wsl_path.replace('\'', "'\\''")));
            }
            candidates.push("\"$HOME/.openstark/bin/openstark-agent\"".into());
        }
        RemoteKind::Ssh => {
            candidates.push("\"$HOME/.openstark/bin/openstark-agent\"".into());
        }
    }

    for candidate in &candidates {
        let check = format!("{candidate} --version 2>/dev/null || true");
        if let Ok(output) = run_remote_command(connection, &check, None)
            && output.contains(&target)
        {
            return Ok(candidate.clone());
        }
    }

    // 版本缺失或不匹配：上传本地 agent
    let local = find_local_agent()?;
    let binary = std::fs::read(&local)
        .with_context(|| format!("读取本地 agent 失败: {}", local.display()))?;
    upload_agent(&binary, &|script, stdin| {
        run_remote_command(connection, script, stdin)
    })?;
    let destination = "\"$HOME/.openstark/bin/openstark-agent\"".to_owned();
    // 校验上传后版本
    let check = format!("{destination} --version 2>/dev/null || true");
    let output = run_remote_command(connection, &check, None)?;
    if !output.contains(&target) {
        anyhow::bail!("远端 agent 上传后版本校验失败: {output}");
    }
    Ok(destination)
}

/// 连接到远端工作区并完成初始化（agent 启动、版本校验、设置根目录）。
pub fn connect(connection: &RemoteConnection) -> Result<RemoteWorkspace> {
    let agent_cmd = prepare_agent(connection)?;
    let command = format!("{agent_cmd} --stdio");
    let handle = RemoteAgent::spawn(connection, &command)?;
    let workspace = RemoteWorkspace::new(connection.clone(), handle);
    workspace.set_root().context("设置远端工作区根目录失败")?;
    Ok(workspace)
}

/// 在已有连接上校验版本（`ping`）。
pub fn verify_ping(handle: &RemoteHandle) -> Result<String> {
    let value = handle.call("ping", serde_json::json!({}))?;
    Ok(value
        .get("version_string")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned())
}

#[cfg(test)]
mod tests {
    use super::windows_to_wsl_path;
    use std::path::Path;

    #[test]
    fn windows_path_converts_to_mnt_path() {
        assert_eq!(
            windows_to_wsl_path(Path::new(r"C:\Apps\OpenStark\bin\openstark-agent")).as_deref(),
            Some("/mnt/c/Apps/OpenStark/bin/openstark-agent")
        );
        assert_eq!(
            windows_to_wsl_path(Path::new(r"D:\repo\openstark-agent")).as_deref(),
            Some("/mnt/d/repo/openstark-agent")
        );
        assert!(windows_to_wsl_path(Path::new("/usr/local/bin/agent")).is_none());
    }
}
