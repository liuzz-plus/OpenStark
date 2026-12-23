//! 远端 agent 端到端测试：运行 agent 二进制，验证 ping、文件操作、搜索与 PTY 转发。

use std::path::PathBuf;
use std::process::Command;

use openstark_remote::RemoteAgent;
use openstark_remote::protocol::version_string;

fn agent_binary() -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("debug");
    for name in ["openstark-agent.exe", "openstark-agent"] {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let musl = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("x86_64-unknown-linux-musl")
        .join("release")
        .join("openstark-agent");
    if musl.is_file() {
        return Some(musl);
    }
    None
}

fn build_agent() {
    let _ = Command::new("cargo")
        .args(["build", "-p", "openstark-agent"])
        .current_dir(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join(".."),
        )
        .status();
}

#[test]
fn agent_ping_and_file_roundtrip() {
    build_agent();
    let Some(agent) = agent_binary() else {
        eprintln!("跳过：未找到 agent 二进制");
        return;
    };
    let root = std::env::temp_dir().join(format!("openstark-agent-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/main.java"), "class Main {}\n").unwrap();

    let handle =
        RemoteAgent::spawn_command(agent.to_str().unwrap(), &["--stdio"]).expect("启动 agent 失败");
    let ping = handle.call("ping", serde_json::json!({})).unwrap();
    assert_eq!(
        ping.get("version_string").and_then(|v| v.as_str()),
        Some(version_string().as_str())
    );
    let root_text = root.to_string_lossy().into_owned();
    handle
        .call("set_root", serde_json::json!({"root": root_text}))
        .unwrap();
    let read = handle
        .call(
            "fs_read",
            serde_json::json!({"root": root_text, "path": "src/main.java"}),
        )
        .unwrap();
    assert_eq!(
        read.get("text").and_then(|v| v.as_str()),
        Some("class Main {}\n")
    );

    handle
        .call(
            "fs_write",
            serde_json::json!({"root": root_text, "path": "src/main.java", "text": "class Changed {}\n"}),
        )
        .unwrap();
    let read = handle
        .call(
            "fs_read",
            serde_json::json!({"root": root_text, "path": "src/main.java"}),
        )
        .unwrap();
    assert_eq!(
        read.get("text").and_then(|v| v.as_str()),
        Some("class Changed {}\n")
    );

    let list = handle
        .call(
            "fs_list",
            serde_json::json!({"root": root_text, "path": ""}),
        )
        .unwrap();
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .any(|item| { item.get("name").and_then(|v| v.as_str()) == Some("src") })
    );

    let hits = handle
        .call(
            "search",
            serde_json::json!({"root": root_text, "pattern": "Changed", "case_sensitive": true}),
        )
        .unwrap();
    assert!(
        hits.as_array()
            .unwrap()
            .iter()
            .any(|hit| { hit.get("path").and_then(|v| v.as_str()) == Some("src/main.java") })
    );

    let session = handle
        .call(
            "pty_open",
            serde_json::json!({"root": root_text, "columns": 80, "rows": 24}),
        )
        .unwrap();
    let session_id = session.get("session").and_then(|v| v.as_u64()).unwrap();
    assert!(session_id >= 1);
    handle
        .call("pty_close", serde_json::json!({"session": session_id}))
        .unwrap();

    handle.close();
    let _ = std::fs::remove_dir_all(&root);
}
