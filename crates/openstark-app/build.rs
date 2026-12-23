//! 生成构建哈希，供升级回滚快照版本标识使用；为 Windows 可执行文件嵌入应用图标。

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

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        let assets = std::path::Path::new(&manifest).join("../../assets");
        println!("cargo:rerun-if-changed={}", assets.join("app.rc").display());
        println!(
            "cargo:rerun-if-changed={}",
            assets.join("icons/app.ico").display()
        );
        if let Err(err) =
            embed_resource::compile(assets.join("app.rc"), embed_resource::NONE).manifest_optional()
        {
            println!("cargo:warning=嵌入应用图标失败: {err}");
        }
    }
}
