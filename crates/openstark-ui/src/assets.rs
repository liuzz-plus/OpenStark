//! 应用图标资源：在 gpui-kit-assets 内置图标集之上，用同一套 Ant Design 图标覆盖同路径图标。
//!
//! 应用与 gpui-component 控件绘制的图标都按 `icons/<name>.svg` 取资源；本资源源对同名路径
//! 优先返回 `assets/icons/ant/<name>.svg`（阿里巴巴 iconfont「Ant Design 官方图标库」），
//! 其余路径回落到内置图标集。文件类型等扩展图标直接走 `icons/ant/<name>.svg`。

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};
use rust_embed::RustEmbed;

/// Ant Design 图标集（`assets/icons/ant/*.svg`，统一 1024 网格与 `currentColor`）。
#[derive(RustEmbed)]
#[folder = "../../assets/icons/ant"]
struct AntIcons;

const ANT_PREFIX: &str = "icons/ant/";

/// OpenStark 图标资源源。
pub struct OpenStarkAssets;

impl AssetSource for OpenStarkAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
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
        Ok(names)
    }
}
