//! 应用图标资源：在 gpui-kit-assets 内置图标集之上，用同一套 Ant Design 图标覆盖同路径图标，
//! 并提供原型 v2 的彩色文件类型图标。
//!
//! 应用与 gpui-component 控件绘制的图标都按 `icons/<name>.svg` 取资源；本资源源对同名路径
//! 优先返回 `assets/icons/ant/<name>.svg`（阿里巴巴 iconfont「Ant Design 官方图标库」），
//! 其余路径回落到内置图标集。彩色文件类型图标按 `file-types/<name>.svg` 取
//! `assets/icons/file-types/<name>.svg`（PKief/vscode-material-icon-theme，MIT）。

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};
use rust_embed::RustEmbed;

/// Ant Design 图标集（`assets/icons/ant/*.svg`，统一 1024 网格与 `currentColor`）。
#[derive(RustEmbed)]
#[folder = "../../assets/icons/ant"]
struct AntIcons;

/// 彩色文件类型图标集（`assets/icons/file-types/*.svg`）。
#[derive(RustEmbed)]
#[folder = "../../assets/icons/file-types"]
struct FileTypeIcons;

const ANT_PREFIX: &str = "icons/ant/";
const FILE_TYPE_PREFIX: &str = "file-types/";

/// OpenStark 图标资源源。
pub struct OpenStarkAssets;

impl AssetSource for OpenStarkAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }
        // 彩色文件类型图标：file-types/<name>.svg
        if let Some(name) = path.strip_prefix(FILE_TYPE_PREFIX)
            && let Some(file) = FileTypeIcons::get(name)
        {
            return Ok(Some(file.data));
        }
        // 扩展图标：icons/ant/<name>.svg
        if let Some(name) = path.strip_prefix(ANT_PREFIX)
            && let Some(file) = AntIcons::get(name)
        {
            return Ok(Some(file.data));
        }
        // 覆盖内置 Lucide 路径：icons/<name>.svg → ant/<name>.svg
        if let Some(name) = path.strip_prefix("icons/")
            && !name.contains('/')
            && let Some(file) = AntIcons::get(name)
        {
            return Ok(Some(file.data));
        }
        <gpui_kit_assets::AllAssets as AssetSource>::load(&gpui_kit_assets::AllAssets, path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut names =
            <gpui_kit_assets::AllAssets as AssetSource>::list(&gpui_kit_assets::AllAssets, path)?;
        for name in AntIcons::iter() {
            let full = format!("{ANT_PREFIX}{name}");
            if full.starts_with(path) {
                names.push(SharedString::from(full));
            }
        }
        for name in FileTypeIcons::iter() {
            let full = format!("{FILE_TYPE_PREFIX}{name}");
            if full.starts_with(path) {
                names.push(SharedString::from(full));
            }
        }
        Ok(names)
    }
}
