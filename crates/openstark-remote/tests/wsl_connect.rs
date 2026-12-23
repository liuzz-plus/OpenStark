//! WSL 连接端到端测试：优先使用本地安装目录 agent 的 /mnt 路径，验证远端工作区调用。

use std::path::PathBuf;

use openstark_remote::config::{RemoteConnection, RemoteKind};
use openstark_remote::{connect, protocol::version_string};

fn wsl_available() -> bool {
    std::process::Command::new("wsl.exe")
        .args(["-d", "Ubuntu-22.04", "--", "bash", "-lc", "true"])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn stage_local_agent() -> bool {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let musl = root
        .join("target")
        .join("x86_64-unknown-linux-musl")
        .join("release")
        .join("openstark-agent");
    if !musl.is_file() {
        return false;
    }
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap();
    let target = dir.join("openstark-agent");
    std::fs::copy(&musl, &target).is_ok()
}

#[test]
fn wsl_workspace_round_trip() {
    if !wsl_available() {
        eprintln!("跳过：WSL Ubuntu-22.04 不可用");
        return;
    }
    if !stage_local_agent() {
        eprintln!("跳过：未找到 musl 构建的 openstark-agent");
        return;
    }
    // 准备远端临时目录
    let root = "/tmp/ostark-remote-it";
    let prep = std::process::Command::new("wsl.exe")
        .args([
            "-d",
            "Ubuntu-22.04",
            "--",
            "bash",
            "-lc",
            &format!("rm -rf {root} && mkdir -p {root}/src && printf 'class A {{}}\\n' > {root}/src/A.java"),
        ])
        .status()
        .unwrap();
    assert!(prep.success());

    let connection = RemoteConnection {
        name: "it".into(),
        kind: RemoteKind::Wsl,
        group: "测试".into(),
        host: "Ubuntu-22.04".into(),
        path: root.into(),
        port: 0,
        identity: String::new(),
    };
    let workspace = connect(&connection).expect("连接 WSL 工作区失败");
    assert_eq!(
        workspace
            .handle
            .call("ping", serde_json::json!({}))
            .unwrap()["version_string"],
        version_string()
    );

    let files = workspace.walk().unwrap();
    assert!(
        files.iter().any(|file| file == "src/A.java"),
        "files={files:?}"
    );
    let text = workspace.read_file("src/A.java").unwrap();
    assert!(text.contains("class A"));

    workspace.write_file("src/A.java", "class B {}\n").unwrap();
    assert_eq!(workspace.read_file("src/A.java").unwrap(), "class B {}\n");

    let hits = workspace
        .handle
        .call(
            "search",
            serde_json::json!({"root": root, "pattern": "class B", "case_sensitive": true}),
        )
        .unwrap();
    assert!(
        hits.as_array()
            .unwrap()
            .iter()
            .any(|hit| { hit.get("path").and_then(|v| v.as_str()) == Some("src/A.java") })
    );

    // WSL 发行版可能未安装 git：有则验证仓库摘要，无则跳过
    let has_git = std::process::Command::new("wsl.exe")
        .args([
            "-d",
            "Ubuntu-22.04",
            "--",
            "bash",
            "-lc",
            "command -v git >/dev/null",
        ])
        .status()
        .map(|status| status.success())
        .unwrap_or(false);
    if has_git {
        let snapshot = workspace
            .handle
            .call("git_snapshot", serde_json::json!({"root": root}))
            .unwrap();
        assert!(snapshot.get("root").is_some());
    }

    workspace.handle.close();
    let _ = std::process::Command::new("wsl.exe")
        .args([
            "-d",
            "Ubuntu-22.04",
            "--",
            "bash",
            "-lc",
            &format!("rm -rf {root}"),
        ])
        .status();
}
