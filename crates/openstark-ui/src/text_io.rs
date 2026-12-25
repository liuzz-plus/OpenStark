//! 文本文件的字符集与换行符处理：按选定字符集读入并转成 UTF-8 文本，保存时再转回。
//!
//! 支持 UTF-8（含 BOM 识别）、GBK、UTF-16LE。读取时优先识别 BOM；无 BOM 时按调用方
//! 指定的字符集解码，解码失败回退 UTF-8，避免打开即乱码或直接报错。

use std::path::Path;

/// 可选字符集（顺序即状态栏下拉顺序）。
pub const ENCODINGS: [&str; 3] = ["UTF-8", "GBK", "UTF-16LE"];

/// 读取结果：转成 UTF-8 的文本 + 实际使用的字符集 + 文件原始换行符。
pub struct DecodedText {
    /// UTF-8 文本（换行符保持文件原样）。
    pub text: String,
    /// 实际用于解码的字符集。
    pub encoding: String,
    /// 文件原始换行符（`"CRLF"` 或 `"LF"`）。
    pub eol: String,
}

/// 按字符集读取文本文件。
pub fn read_text(path: &Path, fallback_encoding: &str) -> std::io::Result<DecodedText> {
    let bytes = std::fs::read(path)?;
    Ok(decode(&bytes, fallback_encoding))
}

/// 按字符集解码字节。判定顺序：BOM → 严格 UTF-8 → GBK → UTF-16LE → UTF-8 容错。
///
/// `fallback_encoding` 是用户显式选择的字符集；给出时优先按它解码（用户最清楚文件编码），
/// 为空时走自动判定。这样 GBK 文件无需手动切换也能正确显示。
pub fn decode(bytes: &[u8], fallback_encoding: &str) -> DecodedText {
    let (text, encoding) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (
            String::from_utf8_lossy(rest).into_owned(),
            "UTF-8".to_owned(),
        )
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (decode_utf16le(rest), "UTF-16LE".to_owned())
    } else if fallback_encoding.eq_ignore_ascii_case("GBK") {
        let (text, _, _) = encoding_rs::GBK.decode(bytes);
        (text.into_owned(), "GBK".to_owned())
    } else if fallback_encoding.eq_ignore_ascii_case("UTF-16LE") {
        (decode_utf16le(bytes), "UTF-16LE".to_owned())
    } else if fallback_encoding.eq_ignore_ascii_case("UTF-8") {
        (
            String::from_utf8_lossy(bytes).into_owned(),
            "UTF-8".to_owned(),
        )
    } else {
        // 自动判定：严格 UTF-8 能过就用 UTF-8（GBK 双字节序列几乎不可能通过校验）
        if let Ok(text) = std::str::from_utf8(bytes) {
            (text.to_owned(), "UTF-8".to_owned())
        } else {
            let (gbk_text, _, gbk_errors) = encoding_rs::GBK.decode(bytes);
            if !gbk_errors {
                (gbk_text.into_owned(), "GBK".to_owned())
            } else if bytes.len().is_multiple_of(2) {
                let utf16 = decode_utf16le(bytes);
                if !utf16.contains('\u{FFFD}') {
                    (utf16, "UTF-16LE".to_owned())
                } else {
                    (
                        String::from_utf8_lossy(bytes).into_owned(),
                        "UTF-8".to_owned(),
                    )
                }
            } else {
                (
                    String::from_utf8_lossy(bytes).into_owned(),
                    "UTF-8".to_owned(),
                )
            }
        }
    };
    let eol = if text.contains("\r\n") { "CRLF" } else { "LF" }.to_owned();
    DecodedText {
        text,
        encoding,
        eol,
    }
}

/// 按字符集编码要写入的文本（`text` 为 UTF-8，换行符已由调用方统一）。
pub fn encode(text: &str, encoding: &str, crlf: bool) -> Vec<u8> {
    let normalized = if crlf {
        text.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        text.replace("\r\n", "\n")
    };
    if encoding.eq_ignore_ascii_case("GBK") {
        let (bytes, _, _) = encoding_rs::GBK.encode(&normalized);
        bytes.into_owned()
    } else if encoding.eq_ignore_ascii_case("UTF-16LE") {
        let mut out = Vec::with_capacity(normalized.len() * 2);
        for ch in normalized.encode_utf16() {
            out.extend_from_slice(&ch.to_le_bytes());
        }
        out
    } else {
        normalized.into_bytes()
    }
}

/// 写出文本文件（按字符集与换行符）。
pub fn write_text(path: &Path, text: &str, encoding: &str, crlf: bool) -> std::io::Result<()> {
    std::fs::write(path, encode(text, encoding, crlf))
}

fn decode_utf16le(bytes: &[u8]) -> String {
    let (pairs, _rest) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gbk_roundtrip_keeps_chinese() {
        let original = "中文内容\n第二行\n";
        let bytes = encode(original, "GBK", false);
        let decoded = decode(&bytes, "GBK");
        assert_eq!(decoded.text, original);
        assert_eq!(decoded.encoding, "GBK");
    }

    #[test]
    fn crlf_switch_is_applied_on_write() {
        let text = "a\nb\n";
        let bytes = encode(text, "UTF-8", true);
        assert!(String::from_utf8(bytes).unwrap().contains("\r\n"));
    }

    #[test]
    fn gbk_detected_without_hint() {
        let bytes = encode(
            "中文内容
",
            "GBK",
            false,
        );
        let decoded = decode(&bytes, "");
        assert_eq!(decoded.encoding, "GBK");
        assert_eq!(
            decoded.text,
            "中文内容
"
        );
    }

    #[test]
    fn utf8_detected_without_hint() {
        let bytes = "中文内容
"
        .as_bytes();
        let decoded = decode(bytes, "");
        assert_eq!(decoded.encoding, "UTF-8");
        assert_eq!(
            decoded.text,
            "中文内容
"
        );
    }

    #[test]
    fn bom_is_detected() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(b"hello");
        let decoded = decode(&bytes, "GBK");
        assert_eq!(decoded.text, "hello");
        assert_eq!(decoded.encoding, "UTF-8");
    }
}
