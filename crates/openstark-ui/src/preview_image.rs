//! 图片预览的原生解码（gpui `img` 元素使用）与元信息读取。

use std::path::Path;

use gpui::{Image, ImageFormat};

/// 图片元信息：宽、高与格式名。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageMeta {
    /// 宽度（像素）。
    pub width: u32,
    /// 高度（像素）。
    pub height: u32,
    /// 格式名（PNG / JPEG / GIF / WebP / SVG 等）。
    pub format: &'static str,
}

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

/// 读取图片尺寸与格式（不完整解码像素）；SVG 只返回格式。
pub fn image_meta(path: impl AsRef<Path>) -> Option<ImageMeta> {
    let path = path.as_ref();
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ext == "svg" {
        return Some(ImageMeta {
            width: 0,
            height: 0,
            format: "SVG",
        });
    }
    let reader = image::ImageReader::open(path).ok()?;
    let reader = reader.with_guessed_format().ok()?;
    let format = reader.format()?;
    let label = match format {
        image::ImageFormat::Png => "PNG",
        image::ImageFormat::Jpeg => "JPEG",
        image::ImageFormat::Gif => "GIF",
        image::ImageFormat::WebP => "WebP",
        image::ImageFormat::Bmp => "BMP",
        image::ImageFormat::Tiff => "TIFF",
        image::ImageFormat::Ico => "ICO",
        _ => "图片",
    };
    let (width, height) = reader.into_dimensions().ok()?;
    Some(ImageMeta {
        width,
        height,
        format: label,
    })
}

#[cfg(test)]
mod tests {
    use super::image_meta;
    use std::io::Write as _;

    #[test]
    fn reads_png_dimensions_and_format() {
        // 1x1 透明 PNG
        let bytes: [u8; 67] = [
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let dir = std::env::temp_dir().join(format!("openstark-img-meta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dot.png");
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(&bytes).unwrap();
        drop(file);
        let meta = image_meta(&path).expect("读取 PNG 元信息失败");
        assert_eq!(meta.width, 1);
        assert_eq!(meta.height, 1);
        assert_eq!(meta.format, "PNG");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
