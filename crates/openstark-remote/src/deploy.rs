//! 远端 agent 部署：版本校验、gzip 压缩上传、sha256 校验与 chmod +x。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Result;
use base64::Engine as _;
use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};

/// 计算字节的 SHA-256 十六进制摘要。
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// 用 gzip 压缩字节（纯 Rust 后端，可在任意平台交叉构建）。
pub fn compress(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes)?;
    encoder.finish()
}

/// 读取本地安装目录的 agent 二进制（同级目录或 `bin/` 下）。
pub fn local_agent_path(exe_dir: &Path) -> PathBuf {
    let candidates = [
        exe_dir.join("openstark-agent"),
        exe_dir.join("bin").join("openstark-agent"),
    ];
    candidates
        .iter()
        .find(|path| path.is_file())
        .cloned()
        .unwrap_or_else(|| exe_dir.join("openstark-agent"))
}

/// 生成远端 agent 的版本校验命令（agent 路径或本地 /mnt 路径）。
pub fn version_command(agent_expr: &str) -> String {
    format!("{agent_expr} --version 2>/dev/null || true")
}

/// 远端命令执行器：接收 shell 命令与可选 stdin，返回 stdout 文本。
pub type RemoteRunner<'a> = &'a dyn Fn(&str, Option<&[u8]>) -> Result<String>;

/// 通过 SSH / WSL 上传 agent 到 `~/.openstark/bin/openstark-agent`。
///
/// 流程：base64 经 stdin 写入 `~/.openstark/tmp/agent.b64` → `base64 -d | gzip -d` 解压到临时文件
/// → 校验 sha256 → 原子 `mv` 到目标路径并 `chmod +x`。
/// `run_remote` 接收远端 shell 命令与可选标准输入，返回 stdout 文本。
pub fn upload_agent(binary: &[u8], run_remote: RemoteRunner<'_>) -> Result<()> {
    let compressed = compress(binary)?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&compressed);
    let expected = sha256_hex(binary);
    let script = "mkdir -p ~/.openstark/bin ~/.openstark/tmp && \
         cat > ~/.openstark/tmp/agent.b64 && \
         base64 -d ~/.openstark/tmp/agent.b64 | gzip -d > ~/.openstark/tmp/openstark-agent.new && \
         sha256sum ~/.openstark/tmp/openstark-agent.new && \
         chmod +x ~/.openstark/tmp/openstark-agent.new && \
         mv -f ~/.openstark/tmp/openstark-agent.new ~/.openstark/bin/openstark-agent && \
         rm -f ~/.openstark/tmp/agent.b64";
    let output = run_remote(script, Some(encoded.as_bytes()))?;
    let remote_hash = output
        .split_whitespace()
        .find(|word| word.len() == 64 && word.chars().all(|c| c.is_ascii_hexdigit()))
        .unwrap_or_default();
    if remote_hash != expected {
        anyhow::bail!("远端 agent sha256 校验不一致：期望 {expected}，实际 {remote_hash}");
    }
    Ok(())
}

/// 在指定 WSL 发行版内执行命令。
pub fn run_wsl(distro: &str, command: &str, stdin: Option<&[u8]>) -> Result<String> {
    let mut cmd = Command::new("wsl.exe");
    cmd.arg("-d")
        .arg(distro)
        .args(["--", "bash", "-lc", command]);
    cmd.stdin(if stdin.is_some() {
        std::process::Stdio::piped()
    } else {
        std::process::Stdio::null()
    });
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn()?;
    if let Some(data) = stdin
        && let Some(mut pipe) = child.stdin.take()
    {
        pipe.write_all(data)?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        anyhow::bail!(
            "wsl 执行失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// 在 SSH 主机上执行命令（BatchMode，不交互）。
pub fn run_ssh(
    host: &str,
    port: u16,
    identity: &str,
    command: &str,
    stdin: Option<&[u8]>,
) -> Result<String> {
    let mut cmd = Command::new("ssh.exe");
    cmd.args([
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "StrictHostKeyChecking=accept-new",
    ]);
    if port > 0 {
        cmd.args(["-p", &port.to_string()]);
    }
    if !identity.trim().is_empty() {
        cmd.args(["-i", identity.trim(), "-o", "IdentitiesOnly=yes"]);
    }
    cmd.arg(host).arg(command);
    cmd.stdin(if stdin.is_some() {
        std::process::Stdio::piped()
    } else {
        std::process::Stdio::null()
    });
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn()?;
    if let Some(data) = stdin
        && let Some(mut pipe) = child.stdin.take()
    {
        pipe.write_all(data)?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        anyhow::bail!(
            "ssh 执行失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::{compress, sha256_hex};

    #[test]
    fn sha256_matches_known_value() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn gzip_round_trips() {
        use std::io::Read;
        let data = b"openstark agent payload".repeat(20);
        let compressed = compress(&data).unwrap();
        let mut decoder = flate2::read::GzDecoder::new(compressed.as_slice());
        let mut restored = Vec::new();
        decoder.read_to_end(&mut restored).unwrap();
        assert_eq!(restored, data);
    }
}
