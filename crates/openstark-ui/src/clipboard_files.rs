//! 系统剪贴板里的文件列表（CF_HDROP）：与应用内外（资源管理器）的复制 / 剪切 / 粘贴互通。

use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
};
use windows::core::PCWSTR;

const CF_HDROP: u32 = 15;
/// 资源管理器用这个私有格式标记列表是复制还是剪切。
const DROP_EFFECT_MOVE: u32 = 2;
/// DROPFILES 头部：指针 + POINT + 两个 BOOL，在 64 位下占 20 字节。
const DROPFILES_SIZE: usize = 20;

/// 剪贴板中的文件列表；`cut` 为 true 表示剪切（粘贴后源被移除）。
#[derive(Debug, PartialEq)]
pub struct ClipboardFiles {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

/// 保证任何返回路径都会关闭剪贴板。
struct ClipboardGuard(());

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

fn open_clipboard() -> Option<ClipboardGuard> {
    unsafe { OpenClipboard(None).ok().map(|_| ClipboardGuard(())) }
}

fn register_format(name: &str) -> u32 {
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) }
}

/// 把路径列表编码为 DROPFILES + 双零结尾的 UTF-16 路径列表。
fn alloc(bytes: usize) -> Result<HGLOBAL, String> {
    unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes).map_err(|err| err.to_string()) }
}

fn encode_drop_files(paths: &[PathBuf]) -> Vec<u16> {
    let mut units: Vec<u16> = vec![0; DROPFILES_SIZE / 2];
    for path in paths {
        units.extend(path.as_os_str().encode_wide());
        units.push(0);
    }
    units.push(0);
    // pFiles：路径列表相对头部的偏移（字节）
    units[0] = DROPFILES_SIZE as u16;
    units[1] = 0;
    // fWide = TRUE
    units[8] = 1;
    units
}

/// 把 UTF-16 内容写入已分配的全局内存。
fn write_drop_files(memory: HGLOBAL, units: &[u16]) -> Result<(), String> {
    // SAFETY: `memory` 是刚分配、尚未交给系统的全局内存，大小不小于 `units`。
    unsafe {
        let target = GlobalLock(memory) as *mut u16;
        if target.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err("无法写入剪贴板".to_owned());
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), target, units.len());
        let _ = GlobalUnlock(memory);
        Ok(())
    }
}

/// 解析 DROPFILES + 双零结尾的 UTF-16 路径列表；`fWide` 为假（ANSI）时不支持。
fn decode_drop_files(units: &[u16]) -> Option<Vec<PathBuf>> {
    if units.len() < DROPFILES_SIZE / 2 || units[8] == 0 {
        return None;
    }
    let offset = u32::from_le_bytes([
        units[0] as u8,
        (units[0] >> 8) as u8,
        units[1] as u8,
        (units[1] >> 8) as u8,
    ]) as usize;
    let list = units.get(offset / 2..)?;
    let mut paths = Vec::new();
    for entry in list.split(|unit| *unit == 0) {
        if entry.is_empty() {
            break;
        }
        paths.push(PathBuf::from(String::from_utf16(entry).ok()?));
    }
    (!paths.is_empty()).then_some(paths)
}

/// 写入文件列表；剪切时附带 Preferred DropEffect = MOVE，资源管理器据此按移动粘贴。
pub fn write(paths: &[PathBuf], cut: bool) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let units = encode_drop_files(paths);
    let bytes = units.len() * 2;
    let _guard = open_clipboard().ok_or("剪贴板正被其他程序占用")?;
    unsafe {
        EmptyClipboard().map_err(|err| err.to_string())?;
        // SAFETY: 分配的内存只写入路径列表；SetClipboardData 成功后所有权转给系统，失败则由本函数释放。
        let memory = alloc(bytes)?;
        write_drop_files(memory, &units)?;
        if let Err(err) = SetClipboardData(CF_HDROP, Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(err.to_string());
        }
        if cut {
            let effect = alloc(4)?;
            if write_drop_files(effect, &[DROP_EFFECT_MOVE as u16, 0]).is_ok()
                && SetClipboardData(
                    register_format("Preferred DropEffect"),
                    Some(HANDLE(effect.0)),
                )
                .is_err()
            {
                let _ = GlobalFree(Some(effect));
            }
        }
    }
    Ok(())
}

/// 清空剪贴板（剪切粘贴完成后使用，避免同一批文件被重复移动）。
pub fn clear() {
    if let Some(_guard) = open_clipboard() {
        unsafe {
            let _ = EmptyClipboard();
        }
    }
}

/// 读取剪贴板中的文件列表；没有文件列表或列表为空时返回 `None`。
pub fn read() -> Option<ClipboardFiles> {
    let _guard = open_clipboard()?;
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP).is_err() {
            return None;
        }
        let handle = GetClipboardData(CF_HDROP).ok()?;
        if handle.0.is_null() {
            return None;
        }
        let base = GlobalLock(HGLOBAL(handle.0)).cast::<u8>();
        if base.is_null() {
            return None;
        }
        // SAFETY: CF_HDROP 数据保证以 DROPFILES 开头，pFiles 指向双零结尾的 UTF-16 列表。
        let paths = decode_drop_files(std::slice::from_raw_parts(base.cast::<u16>(), 1_000_000))?;
        let _ = GlobalUnlock(HGLOBAL(handle.0));
        if paths.is_empty() {
            return None;
        }
        let cut = read_drop_effect() == DROP_EFFECT_MOVE;
        Some(ClipboardFiles { paths, cut })
    }
}

/// 读取 Preferred DropEffect（剪切 = 2）；缺失时按复制处理。
fn read_drop_effect() -> u32 {
    // SAFETY: 仅在持剪贴板的函数内调用，句柄经非空校验后再读取。
    unsafe {
        let format = register_format("Preferred DropEffect");
        if format == 0 || IsClipboardFormatAvailable(format).is_err() {
            return 0;
        }
        let Ok(handle) = GetClipboardData(format) else {
            return 0;
        };
        if handle.0.is_null() {
            return 0;
        }
        let source = GlobalLock(HGLOBAL(handle.0)).cast::<u32>();
        if source.is_null() {
            return 0;
        }
        let effect = *source;
        let _ = GlobalUnlock(HGLOBAL(handle.0));
        effect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_files_round_trip() {
        let paths = vec![
            PathBuf::from(r"C:\proj\a.txt"),
            PathBuf::from(r"C:\proj\中文 目录"),
        ];
        let units = encode_drop_files(&paths);
        assert_eq!(decode_drop_files(&units), Some(paths));
    }

    #[test]
    fn drop_files_rejects_ansi_or_truncated() {
        let mut units = encode_drop_files(&[PathBuf::from(r"C:\a.txt")]);
        units[8] = 0;
        assert_eq!(decode_drop_files(&units), None);
        assert_eq!(decode_drop_files(&units[..4]), None);
    }
}
