//! 生成构建哈希：远端 agent 与本地应用版本绑定（同一 commit 构建）。
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=OPENSTARK_BUILD_HASH");
    // 提交或切换分支后重新计算构建哈希
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/refs");
    let hash = std::env::var("OPENSTARK_BUILD_HASH")
        .ok()
        .unwrap_or_else(|| {
            let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
            Command::new("git")
                .args(["rev-parse", "--short=8", "HEAD"])
                .current_dir(manifest)
                .output()
                .ok()
                .filter(|out| out.status.success())
                .and_then(|out| String::from_utf8(out.stdout).ok())
                .map(|text| text.trim().to_owned())
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| "unknown".to_owned())
        });
    println!("cargo:rustc-env=OPENSTARK_BUILD_HASH={hash}");
}
