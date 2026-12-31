//! 后台 tokio 运行时承载层。
//!
//! 数据库、连接等需要异步 I/O 的模块统一在后台 tokio runtime 上执行，不占用
//! UI 线程：UI 侧只在 gpui 的 `cx.spawn` 里等待 `async_channel` 回传结果。
//!
//! 约定：
//! - 需要 `tokio` 的 crate 逻辑放在 `tokio::runtime::Handle` 上执行（`spawn` 异步任务、
//!   `spawn_blocking` 同步驱动 / 文件 I/O）。
//! - 结果通过 `async_channel` 回传，UI 侧用 `cx.spawn(async move |this, cx| { let out = rx.recv().await; ... })`
//!   更新状态；不使用回调跨线程直接碰 UI。
//! - 运行时惰性创建：首次使用才启动 worker 线程，未启用数据库 / 连接时不占空载内存。
//! - 应用退出时由 `AppShell` 的 `on_app_quit` 调用 [`shutdown`] 回收运行时。

use std::future::Future;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tokio::runtime::{Builder, Handle, Runtime};
use tokio::task::JoinHandle;

static RUNTIME: OnceLock<Mutex<Option<Runtime>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<Runtime>> {
    RUNTIME.get_or_init(|| Mutex::new(None))
}

/// worker 线程数：I/O 型后台任务足够，限制上限以控制空闲内存。
fn worker_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 4)
}

fn build_runtime() -> Runtime {
    Builder::new_multi_thread()
        .worker_threads(worker_threads())
        .thread_name("openstark-bg")
        .enable_all()
        .build()
        .expect("创建后台 tokio runtime 失败")
}

/// 取得后台运行时句柄；首次调用时创建运行时。
pub fn handle() -> Handle {
    let mut guard = slot().lock().unwrap_or_else(|err| err.into_inner());
    if guard.is_none() {
        *guard = Some(build_runtime());
    }
    guard
        .as_ref()
        .expect("后台 tokio runtime 已初始化")
        .handle()
        .clone()
}

/// 在后台运行时上提交异步任务。
pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    handle().spawn(future)
}

/// 在后台运行时上提交阻塞任务（同步驱动、文件与网络阻塞调用）。
pub fn spawn_blocking<F, R>(job: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    handle().spawn_blocking(job)
}

/// 提交异步任务，结果经 `async_channel` 回传给 UI 侧 `cx.spawn` 等待。
pub fn spawn_job<F, R>(future: F) -> async_channel::Receiver<R>
where
    F: Future<Output = R> + Send + 'static,
    R: Send + 'static,
{
    let (tx, rx) = async_channel::bounded(1);
    spawn(async move {
        let out = future.await;
        let _ = tx.send(out).await;
    });
    rx
}

/// 提交阻塞任务，结果经 `async_channel` 回传给 UI 侧 `cx.spawn` 等待。
pub fn spawn_blocking_job<F, R>(job: F) -> async_channel::Receiver<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let (tx, rx) = async_channel::bounded(1);
    spawn_blocking(move || {
        let out = job();
        let _ = tx.send_blocking(out);
    });
    rx
}

/// 关闭后台运行时并回收 worker 线程；下次调用 [`handle`] 会按需重新创建。
pub fn shutdown(timeout: Duration) {
    let runtime = slot().lock().unwrap_or_else(|err| err.into_inner()).take();
    let Some(runtime) = runtime else {
        return;
    };
    // 在运行时线程内调用时不能阻塞等待，退回后台关闭避免 panic。
    if Handle::try_current().is_ok() {
        runtime.shutdown_background();
    } else {
        runtime.shutdown_timeout(timeout);
    }
}

#[cfg(test)]
mod tests {
    use super::{handle, shutdown, spawn, spawn_blocking_job, spawn_job};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    /// 运行时是进程级单例，测试串行执行，避免 `shutdown` 影响并发测试。
    static SERIAL: Mutex<()> = Mutex::new(());

    #[test]
    fn blocking_job_delivers_result_over_channel() {
        let _guard = SERIAL.lock().unwrap_or_else(|err| err.into_inner());
        let rx = spawn_blocking_job(|| 21 * 2);
        assert_eq!(rx.recv_blocking().unwrap(), 42);
    }

    #[test]
    fn async_job_delivers_result_over_channel() {
        let _guard = SERIAL.lock().unwrap_or_else(|err| err.into_inner());
        let rx = spawn_job(async { String::from("done") });
        assert_eq!(rx.recv_blocking().unwrap(), "done");
    }

    #[test]
    fn worker_threads_are_named_for_diagnostics() {
        let _guard = SERIAL.lock().unwrap_or_else(|err| err.into_inner());
        let name = spawn_blocking_job(|| std::thread::current().name().map(str::to_owned))
            .recv_blocking()
            .unwrap();
        assert!(
            name.as_deref()
                .is_some_and(|n| n.starts_with("openstark-bg")),
            "blocking 线程应带运行时线程名前缀，实际 {name:?}"
        );
        let worker = spawn_job(async { std::thread::current().name().map(str::to_owned) })
            .recv_blocking()
            .unwrap();
        assert_eq!(worker.as_deref(), Some("openstark-bg"));
    }

    #[test]
    fn shutdown_reclaims_runtime_and_allows_restart() {
        let _guard = SERIAL.lock().unwrap_or_else(|err| err.into_inner());
        // 先启动并跑一个任务
        let before = spawn_blocking_job(|| 1).recv_blocking().unwrap();
        assert_eq!(before, 1);
        let id_before = handle().id();
        shutdown(Duration::from_secs(1));
        // 关闭后按需重新创建新的 runtime，旧 runtime 已回收。
        let after = spawn_blocking_job(|| 2).recv_blocking().unwrap();
        assert_eq!(after, 2);
        let id_after = handle().id();
        assert_ne!(id_before, id_after, "shutdown 后重新创建的是新的 runtime");
    }

    #[test]
    fn spawn_returns_join_handle_with_output() {
        let _guard = SERIAL.lock().unwrap_or_else(|err| err.into_inner());
        let join = spawn(async { 7 });
        let out = handle().block_on(join).unwrap();
        assert_eq!(out, 7);
    }

    /// 在 UI 线程提交阻塞任务本身不阻塞当前线程：提交耗时远低于 16ms 帧预算。
    #[gpui::test]
    fn submitting_blocking_job_keeps_ui_thread_responsive(cx: &mut gpui::TestAppContext) {
        let (submit_cost, rx) = cx.update(|_cx| {
            let start = Instant::now();
            let rx = spawn_blocking_job(|| {
                std::thread::sleep(Duration::from_millis(60));
                7
            });
            (start.elapsed(), rx)
        });
        assert!(
            submit_cost < Duration::from_millis(16),
            "UI 线程提交阻塞任务超过 16ms 帧预算: {submit_cost:?}"
        );
        assert_eq!(rx.recv_blocking().unwrap(), 7);
    }

    /// 「提交任务 → 通道回传 → UI 回调」链路：后台结果回到 gpui 任务。
    #[gpui::test]
    async fn job_result_reaches_ui_callback(cx: &mut gpui::TestAppContext) {
        // 后台结果由 tokio 线程唤醒 gpui 任务，需要允许测试调度器实际等待跨线程唤醒。
        cx.executor().allow_parking();
        let rx = spawn_blocking_job(|| String::from("from-tokio"));
        let seen = std::rc::Rc::new(std::cell::RefCell::new(None));
        let seen_in_task = seen.clone();
        let task = cx.update(|cx| {
            cx.spawn(async move |_cx| {
                let value = rx.recv().await.unwrap_or_default();
                *seen_in_task.borrow_mut() = Some(value);
            })
        });
        task.await;
        assert_eq!(seen.borrow().as_deref(), Some("from-tokio"));
    }
}
