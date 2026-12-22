//! 图片预览的原生解码（gpui `img` 元素使用）。

use std::path::Path;

use gpui::{Image, ImageFormat};

/// 读取并识别图片文件，返回可用于 `gpui::img` 的 `Image`。
pub fn load_native_image(path: impl AsRef<Path>) -> Option<Image> {
    let path = path.as_ref();
    let bytes = std::fs::read(path).ok()?;
    let format = image::guess_format(&bytes).ok()?;
    let format = match format {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        image::ImageFormat::Tiff => ImageFormat::Tiff,
        image::ImageFormat::Ico => ImageFormat::Ico,
        _ => {
            // SVG 等格式交给 gpui 解码器（ImageFormat::Svg 仅按扩展名判断）
            let ext = path
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ext == "svg" {
                ImageFormat::Svg
            } else {
                return None;
            }
        }
    };
    Some(Image::from_bytes(format, bytes))
}
