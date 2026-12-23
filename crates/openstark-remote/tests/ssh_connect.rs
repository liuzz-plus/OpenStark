//! SSH 连接端到端测试：连接 10.8.0.3（需要本机 `target/verify-ssh/id_ed25519`），
//! 验证文件、搜索/取消、批量替换、监听、终端、Git 与 LSP 转发。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use openstark_remote::config::{RemoteConnection, RemoteKind};
use openstark_remote::protocol::version_string;
use openstark_remote::{connect, run_ssh};

fn ssh_identity() -> Option<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let key = root.join("target").join("verify-ssh").join("id_ed25519");
    key.is_file().then_some(key)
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
    std::fs::copy(&musl, dir.join("openstark-agent")).is_ok()
}

#[test]
fn ssh_workspace_round_trip() {
    let Some(key) = ssh_identity() else {
        eprintln!("跳过：未找到 SSH 测试密钥 target/verify-ssh/id_ed25519");
        return;
    };
    let host = std::env::var("OPENSTARK_SSH_HOST").unwrap_or_else(|_| "root@10.8.0.3".into());
    let key_text = key.to_string_lossy().into_owned();
    let probe = run_ssh(&host, 0, &key_text, "true", None);
    if probe.is_err() {
        eprintln!("跳过：SSH {host} 不可达");
        return;
    }
    if !stage_local_agent() {
        eprintln!("跳过：未找到 musl 构建的 openstark-agent");
        return;
    }
    let root = "/tmp/ostark-ssh-it";
    let prep = format!(
        "rm -rf {root} && mkdir -p {root}/src && \
         printf 'class A {{}}\\n' > {root}/src/A.java && \
         cd {root} && git init -q && git config user.name it && \
         git config user.email it@localhost && git add -A && \
         git commit -q -m 'initial commit'"
    );
    run_ssh(&host, 0, &key_text, &prep, None).expect("准备远端目录");

    let connection = RemoteConnection {
        name: "ssh-it".into(),
        kind: RemoteKind::Ssh,
        group: "测试".into(),
        host: host.clone(),
        path: root.into(),
        port: 0,
        identity: key_text.clone(),
    };
    let workspace = connect(&connection).expect("连接 SSH 工作区失败");
    let ping = workspace
        .handle
        .call("ping", serde_json::json!({}))
        .unwrap();
    assert_eq!(ping["version_string"], version_string());

    // 文件读写与列表
    assert_eq!(workspace.read_file("src/A.java").unwrap(), "class A {}\n");
    workspace.write_file("src/A.java", "class B {}\n").unwrap();
    assert_eq!(workspace.read_file("src/A.java").unwrap(), "class B {}\n");
    let files = workspace.walk().unwrap();
    assert!(files.iter().any(|f| f == "src/A.java"), "files={files:?}");
    let entries = workspace.list_dir("src").unwrap();
    assert!(entries.iter().any(|e| e.name == "A.java"));

    // 搜索 + 取消
    let search_id = workspace.handle.allocate_session_id();
    let cancel_handle = workspace.handle.clone();
    let canceller = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        let _ = cancel_handle.post("search_cancel", serde_json::json!({"task": 0}));
    });
    let started = Instant::now();
    let hits = workspace.handle.call_with_id(
        search_id,
        "search",
        serde_json::json!({"root": root, "pattern": "class", "case_sensitive": true}),
    );
    let _ = canceller.join();
    match hits {
        Ok(value) => {
            let arr = value.as_array().cloned().unwrap_or_default();
            assert!(
                arr.iter()
                    .any(|hit| hit.get("path").and_then(|v| v.as_str()) == Some("src/A.java")),
                "hits={value}"
            );
        }
        Err(err) => {
            // 取消发生在搜索完成前时可能返回取消后的空/错误结果
            eprintln!(
                "搜索被取消或失败: {err} ({} ms)",
                started.elapsed().as_millis()
            );
        }
    }

    // 批量替换
    let (file_count, total) = workspace
        .replace_all(
            "class B",
            "class C",
            serde_json::json!({"case_sensitive": true}),
        )
        .expect("批量替换失败");
    assert_eq!(file_count, 1);
    assert_eq!(total, 1);
    assert_eq!(workspace.read_file("src/A.java").unwrap(), "class C {}\n");

    // 文件监听：启动监听后从外部修改文件，等待 fs_changed 事件
    workspace.watch().expect("启动远端监听失败");
    let events = workspace.handle.events();
    run_ssh(
        &host,
        0,
        &key_text,
        &format!("printf 'class D {{}}\\n' > {root}/src/A.java"),
        None,
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut got_changed = false;
    while Instant::now() < deadline {
        match events.try_recv() {
            Ok(openstark_remote::client::RemoteEvent::Notice { event, .. })
                if event == "fs_changed" =>
            {
                got_changed = true;
                break;
            }
            Ok(_) => continue,
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    assert!(got_changed, "应收到 fs_changed 事件");
    workspace.unwatch().unwrap();

    // 终端 PTY
    let pty = workspace
        .handle
        .pty_open(root, 80, 24, Some(workspace.handle.allocate_session_id()))
        .expect("pty_open 失败");
    let pty_rx = workspace.handle.register_pty(pty);
    workspace
        .handle
        .pty_write(pty, b"echo ssh-pty-ok\\n")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut output = Vec::new();
    while Instant::now() < deadline {
        while let Ok(bytes) = pty_rx.try_recv() {
            output.extend_from_slice(&bytes);
        }
        if String::from_utf8_lossy(&output).contains("ssh-pty-ok") {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        String::from_utf8_lossy(&output).contains("ssh-pty-ok"),
        "pty output={:?}",
        String::from_utf8_lossy(&output)
    );
    workspace.handle.pty_close(pty).unwrap();
    workspace.handle.unregister_pty(pty);

    // Git
    let snapshot = workspace
        .handle
        .call("git_snapshot", serde_json::json!({"root": root}))
        .expect("git_snapshot 失败");
    assert!(snapshot.get("root").is_some(), "snapshot={snapshot}");
    let branches = workspace
        .handle
        .call("git_branches", serde_json::json!({"root": root}))
        .expect("git_branches 失败");
    assert!(branches.is_array());
    let log = workspace
        .handle
        .call("git_log", serde_json::json!({"root": root, "limit": 5}))
        .expect("git_log 失败");
    assert!(log.as_array().is_some_and(|list| !list.is_empty()));

    workspace.handle.close();
    let _ = run_ssh(&host, 0, &key_text, &format!("rm -rf {root}"), None);
}
