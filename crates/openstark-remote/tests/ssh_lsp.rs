//! SSH 远端 LSP 实机测试：在 10.8.0.3 上启动 typescript-language-server，
//! 经 agent 转发 initialize / didOpen / hover / completion / shutdown。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use openstark_remote::config::{RemoteConnection, RemoteKind};
use openstark_remote::{connect, run_ssh};

fn ssh_identity() -> Option<PathBuf> {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("verify-ssh")
        .join("id_ed25519");
    key.is_file().then_some(key)
}

fn stage_local_agent() -> bool {
    let musl = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("x86_64-unknown-linux-musl")
        .join("release")
        .join("openstark-agent");
    if !musl.is_file() {
        return false;
    }
    let exe = std::env::current_exe().unwrap();
    std::fs::copy(&musl, exe.parent().unwrap().join("openstark-agent")).is_ok()
}

#[test]
fn ssh_remote_lsp_round_trip() {
    let Some(key) = ssh_identity() else {
        eprintln!("跳过：未找到 SSH 测试密钥");
        return;
    };
    let host = std::env::var("OPENSTARK_SSH_HOST").unwrap_or_else(|_| "root@10.8.0.3".into());
    let key_text = key.to_string_lossy().into_owned();
    if run_ssh(&host, 0, &key_text, "true", None).is_err() {
        eprintln!("跳过：SSH {host} 不可达");
        return;
    }
    if !stage_local_agent() {
        eprintln!("跳过：未找到 musl agent");
        return;
    }
    let has_ts = run_ssh(
        &host,
        0,
        &key_text,
        "bash -lc 'command -v typescript-language-server >/dev/null && echo yes || echo no'",
        None,
    )
    .map(|out| out.contains("yes"))
    .unwrap_or(false);
    if !has_ts {
        eprintln!("跳过：远端未安装 typescript-language-server");
        return;
    }

    let root = "/tmp/ostark-ssh-lsp";
    let prep = format!(
        "rm -rf {root} && mkdir -p {root} && \
         printf 'export function greet(name: string) {{\\n  return \"hi \" + name;\\n}}\\nconst x = greet(\"a\");\\n' > {root}/main.ts"
    );
    run_ssh(&host, 0, &key_text, &prep, None).unwrap();

    let connection = RemoteConnection {
        name: "ssh-lsp".into(),
        kind: RemoteKind::Ssh,
        group: "测试".into(),
        host: host.clone(),
        path: root.into(),
        port: 0,
        identity: key_text.clone(),
    };
    let workspace = connect(&connection).expect("连接 SSH 工作区失败");
    let handle = workspace.handle.clone();

    // 预分配 server id 并注册消息路由
    let server_id = handle.allocate_session_id();
    let messages = handle.register_lsp(server_id);
    let started = handle
        .lsp_start(root, "typescript", Some(server_id))
        .expect("lsp_start 失败");
    assert_eq!(started, server_id);

    let mut next_id: u64 = 1;
    let mut request = |method: &str, params: serde_json::Value| -> u64 {
        let id = next_id;
        next_id += 1;
        handle
            .call(
                "lsp_send",
                serde_json::json!({
                    "server": server_id,
                    "message": {
                        "jsonrpc": "2.0",
                        "id": id,
                        "method": method,
                        "params": params,
                    }
                }),
            )
            .unwrap();
        id
    };
    let notify = |method: &str, params: serde_json::Value| {
        handle
            .call(
                "lsp_send",
                serde_json::json!({
                    "server": server_id,
                    "message": {
                        "jsonrpc": "2.0",
                        "method": method,
                        "params": params,
                    }
                }),
            )
            .unwrap();
    };

    let uri = format!("file://{}/main.ts", root);
    let init_id = request(
        "initialize",
        serde_json::json!({
            "processId": null,
            "rootUri": format!("file://{root}"),
            "capabilities": {
                "textDocument": {
                    "hover": {"contentFormat": ["markdown", "plaintext"]},
                    "completion": {"completionItem": {"snippetSupport": false}},
                }
            },
            "workspaceFolders": [{"uri": format!("file://{root}"), "name": "workspace"}],
        }),
    );

    let wait_response = |id: u64, timeout: Duration| -> serde_json::Value {
        let deadline = Instant::now() + timeout;
        let mut other = Vec::new();
        while Instant::now() < deadline {
            match messages.recv_blocking() {
                Ok(message) => {
                    if message.get("id").and_then(|v| v.as_u64()) == Some(id)
                        && message.get("method").is_none()
                    {
                        for item in other {
                            // 无法直接回放，丢弃非目标消息（测试只关心目标响应）
                            let _ = item;
                        }
                        return message;
                    }
                    other.push(message);
                }
                Err(_) => break,
            }
        }
        panic!("等待 LSP 响应超时: id={id}");
    };

    let init = wait_response(init_id, Duration::from_secs(20));
    assert!(init.get("result").is_some(), "initialize 响应异常: {init}");
    notify("initialized", serde_json::json!({}));

    let text = std::fs::read_to_string(format!("{}{}", "", "")).unwrap_or_default();
    let _ = text;
    notify(
        "textDocument/didOpen",
        serde_json::json!({
            "textDocument": {
                "uri": uri,
                "languageId": "typescript",
                "version": 1,
                "text": "export function greet(name: string) {\n  return \"hi \" + name;\n}\nconst x = greet(\"a\");\n",
            }
        }),
    );

    // hover 在 greet 调用处
    let hover_id = request(
        "textDocument/hover",
        serde_json::json!({
            "textDocument": {"uri": uri},
            "position": {"line": 3, "character": 10},
        }),
    );
    let hover = wait_response(hover_id, Duration::from_secs(15));
    let hover_text = hover.to_string();
    assert!(
        hover.get("result").is_some() && !hover.get("result").unwrap().is_null(),
        "hover 应有结果: {hover_text}"
    );

    // completion
    let comp_id = request(
        "textDocument/completion",
        serde_json::json!({
            "textDocument": {"uri": uri},
            "position": {"line": 3, "character": 16},
        }),
    );
    let completion = wait_response(comp_id, Duration::from_secs(15));
    let comp_text = completion
        .get("result")
        .map(|v| v.to_string())
        .unwrap_or_default();
    assert!(
        comp_text.contains("greet") || comp_text.contains("items"),
        "completion 应包含结果: {comp_text}"
    );

    let _ = handle.call("lsp_stop", serde_json::json!({"server": server_id}));
    handle.unregister_lsp(server_id);
    handle.close();
    let _ = run_ssh(&host, 0, &key_text, &format!("rm -rf {root}"), None);
}
