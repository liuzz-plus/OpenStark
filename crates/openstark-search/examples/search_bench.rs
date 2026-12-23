//! 搜索性能基准：对指定目录执行一次全文搜索并输出耗时与命中数。
//!
//! 运行：`cargo run --release -p openstark-search --example search_bench -- <目录> <模式> [--regex]`

use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(root) = args.next() else {
        eprintln!("用法: search_bench <目录> <模式> [--regex]");
        std::process::exit(2);
    };
    let Some(pattern) = args.next() else {
        eprintln!("用法: search_bench <目录> <模式> [--regex]");
        std::process::exit(2);
    };
    let regex = args.any(|arg| arg == "--regex");
    let options = openstark_search::SearchOptions {
        regex,
        ..Default::default()
    };

    let start = Instant::now();
    let hits = match openstark_search::search(&root, &pattern, &options) {
        Ok(hits) => hits,
        Err(err) => {
            eprintln!("搜索失败: {err}");
            std::process::exit(1);
        }
    };
    let elapsed = start.elapsed();
    println!(
        "root={root} pattern={pattern} regex={regex} hits={} elapsed_ms={:.1}",
        hits.len(),
        elapsed.as_secs_f64() * 1000.0
    );
}
