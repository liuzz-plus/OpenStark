//! OpenStark 应用入口：初始化数据目录、日志与 gpui 窗口。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod rollback;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gpui::prelude::*;
use gpui::{App, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_component::{Root, Theme, ThemeMode};
use openstark_ui::AppShell;
use openstark_ui::actions::bind_with;
use openstark_ui::settings::Settings;
use openstark_ui::syntax::register_extra_languages;
use tracing_subscriber::EnvFilter;

const DATA_SUBDIRS: [&str; 6] = ["config", "cache", "tmp", "logs", "state", "knowledge"];

/// 返回数据目录：`OPENSTARK_DATA_DIR` 优先；
/// 安装布局（`<install>/bin/OpenStark.exe`）落在 `<install>/data`；
/// 开发运行落在可执行文件同级的 `data/`（位于 `target/` 内）。
fn resolve_data_dir(exe_path: &Path, override_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = override_dir {
        return dir.to_path_buf();
    }
    let exe_dir = exe_path.parent().unwrap_or_else(|| Path::new("."));
    if exe_dir.file_name().and_then(|name| name.to_str()) == Some("bin")
        && let Some(root) = exe_dir.parent()
    {
        return root.join("data");
    }
    exe_dir.join("data")
}

/// 数据目录路径（见 [`resolve_data_dir`]）。
pub fn data_dir() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("OpenStark.exe"));
    let override_dir = std::env::var_os("OPENSTARK_DATA_DIR").map(PathBuf::from);
    resolve_data_dir(&exe, override_dir.as_deref())
}

/// 创建 `data/` 子目录并清空 `data/tmp`。
fn prepare_data_dir(root: &Path) -> io::Result<()> {
    for sub in DATA_SUBDIRS {
        fs::create_dir_all(root.join(sub))?;
    }
    let tmp = root.join("tmp");
    for entry in fs::read_dir(&tmp)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// 初始化日志到 `data/logs/openstark.log`。
fn init_logging(root: &Path) {
    let log_path = root.join("logs").join("openstark.log");
    let Ok(file) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
    else {
        return;
    };
    let filter =
        EnvFilter::try_from_env("OPENSTARK_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(Mutex::new(file))
        .try_init();
}

fn run() -> anyhow::Result<()> {
    let data = data_dir();
    prepare_data_dir(&data)?;
    init_logging(&data);
    tracing::info!(data_dir = %data.display(), "OpenStark 启动");
    // 升级回滚快照：保留当前版本与上一版 bin/ 备份到 data/rollback/
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
        && let Err(err) = rollback::prepare_rollback(&data, exe_dir)
    {
        tracing::warn!(error = %err, "准备回滚快照失败");
    }

    let startup_settings = Settings::load(&data);
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            register_extra_languages();
            Theme::change(ThemeMode::Dark, None, cx);
            bind_with(cx, &startup_settings.shortcuts);

            let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.), px(600.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("OpenStark".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                app_owns_titlebar_drag: true,
                ..Default::default()
            };
            cx.open_window(options, |window, cx| {
                let shell = cx.new(|cx| AppShell::new(window, cx));
                cx.new(|cx| Root::new(shell, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });

    Ok(())
}

fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--uninstall-prompt") {
        let install_dir = args.next().map(PathBuf::from);
        uninstall_prompt(install_dir.as_deref());
        return;
    }

    if let Err(err) = run() {
        tracing::error!(error = %err, "OpenStark 启动失败");
        eprintln!("OpenStark 启动失败: {err:#}");
        report_fatal(&format!("{err:#}"));
        std::process::exit(1);
    }
}

/// 卸载提示：默认保留 `data/`；用户确认时才删除（含 `knowledge/` 知识库）。
fn uninstall_prompt(install_dir: Option<&Path>) {
    let Some(data_dir) = install_dir.map(|dir| dir.join("data")) else {
        return;
    };
    if !data_dir.exists() {
        return;
    }
    let message = format!(
        "OpenStark 已卸载。\n\n\
         data 目录保存着配置与知识库：\n{}\n\n\
         选择“是”将删除 data 目录（包括 knowledge 知识库，不可恢复）。\n\
         选择“否”将保留 data 目录。\n\n\
         建议在删除前先备份 knowledge 目录。",
        data_dir.display()
    );
    if confirm_delete_data(&message) {
        let _ = fs::remove_dir_all(&data_dir);
    }
}

#[cfg(target_os = "windows")]
fn confirm_delete_data(message: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MessageBoxW,
    };
    use windows::core::HSTRING;

    let caption = HSTRING::from("OpenStark 卸载");
    let content = HSTRING::from(message);
    // SAFETY: 无父窗口，两个字符串在调用期间有效。
    let result = unsafe {
        MessageBoxW(
            None,
            &content,
            &caption,
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    };
    result == IDYES
}

#[cfg(not(target_os = "windows"))]
fn confirm_delete_data(_message: &str) -> bool {
    false
}

#[cfg(target_os = "windows")]
fn report_fatal(message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::HSTRING;

    let caption = HSTRING::from("OpenStark");
    let content = HSTRING::from(message);
    // SAFETY: 无父窗口，两个字符串在调用期间有效。
    unsafe {
        let _ = MessageBoxW(None, &content, &caption, MB_OK | MB_ICONERROR);
    }
}

#[cfg(not(target_os = "windows"))]
fn report_fatal(_message: &str) {}

#[cfg(test)]
mod tests {
    use super::resolve_data_dir;
    use std::path::Path;

    #[test]
    fn installed_layout_uses_install_root_data() {
        let dir = resolve_data_dir(Path::new(r"C:\Apps\OpenStark\bin\OpenStark.exe"), None);
        assert_eq!(dir, Path::new(r"C:\Apps\OpenStark\data"));
    }

    #[test]
    fn dev_layout_uses_exe_dir_data() {
        let dir = resolve_data_dir(Path::new(r"C:\repo\target\debug\OpenStark.exe"), None);
        assert_eq!(dir, Path::new(r"C:\repo\target\debug\data"));
    }

    #[test]
    fn env_override_wins() {
        let dir = resolve_data_dir(
            Path::new(r"C:\Apps\OpenStark\bin\OpenStark.exe"),
            Some(Path::new(r"D:\stark-data")),
        );
        assert_eq!(dir, Path::new(r"D:\stark-data"));
    }
}
