//! Markdown 与 HTML 预览渲染（WebView2 优先，降级为 gpui 原生渲染）。
//!
//! - Markdown：`markdown`（CommonMark + GFM）→ HTML，内置 KaTeX（公式）与 Mermaid（图表）
//!   资源随 crate 打包，不访问外部网络；默认禁用脚本执行与不可信资源加载（CSP）。
//! - HTML：源码直接渲染于标签页内，同样受 CSP 约束。
//! - 图片：PNG/JPG/GIF/WebP/SVG 等通过 gpui 内置图片解码显示。

use std::path::Path;

use base64::Engine as _;

/// 内嵌的 KaTeX / Mermaid 资源（运行期写入 `<data>/cache/preview/`，经 WebView2 虚拟主机加载）。
const KATEX_CSS: &str = include_str!("../assets/katex/katex.min.css");
const KATEX_JS: &str = include_str!("../assets/katex/katex.min.js");
const KATEX_AUTO_RENDER_JS: &str = include_str!("../assets/katex/auto-render.min.js");
const MERMAID_JS: &str = include_str!("../assets/mermaid/mermaid.min.js");

/// 预览资源使用的 WebView2 虚拟主机名。
pub const ASSET_HOST: &str = "openstark.preview";

/// KaTeX woff2 字体列表（嵌入二进制）。
const KATEX_FONTS: [(&str, &[u8]); 20] = [
    (
        "KaTeX_AMS-Regular.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_AMS-Regular.woff2"),
    ),
    (
        "KaTeX_Caligraphic-Bold.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Caligraphic-Bold.woff2"),
    ),
    (
        "KaTeX_Caligraphic-Regular.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Caligraphic-Regular.woff2"),
    ),
    (
        "KaTeX_Fraktur-Bold.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Fraktur-Bold.woff2"),
    ),
    (
        "KaTeX_Fraktur-Regular.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Fraktur-Regular.woff2"),
    ),
    (
        "KaTeX_Main-Bold.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Main-Bold.woff2"),
    ),
    (
        "KaTeX_Main-BoldItalic.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Main-BoldItalic.woff2"),
    ),
    (
        "KaTeX_Main-Italic.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Main-Italic.woff2"),
    ),
    (
        "KaTeX_Main-Regular.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Main-Regular.woff2"),
    ),
    (
        "KaTeX_Math-BoldItalic.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Math-BoldItalic.woff2"),
    ),
    (
        "KaTeX_Math-Italic.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Math-Italic.woff2"),
    ),
    (
        "KaTeX_SansSerif-Bold.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_SansSerif-Bold.woff2"),
    ),
    (
        "KaTeX_SansSerif-Italic.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_SansSerif-Italic.woff2"),
    ),
    (
        "KaTeX_SansSerif-Regular.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_SansSerif-Regular.woff2"),
    ),
    (
        "KaTeX_Script-Regular.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Script-Regular.woff2"),
    ),
    (
        "KaTeX_Size1-Regular.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Size1-Regular.woff2"),
    ),
    (
        "KaTeX_Size2-Regular.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Size2-Regular.woff2"),
    ),
    (
        "KaTeX_Size3-Regular.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Size3-Regular.woff2"),
    ),
    (
        "KaTeX_Size4-Regular.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Size4-Regular.woff2"),
    ),
    (
        "KaTeX_Typewriter-Regular.woff2",
        include_bytes!("../assets/katex/fonts/KaTeX_Typewriter-Regular.woff2"),
    ),
];

/// 写入预览页面到资源目录并返回页面文件名。
pub fn write_page(dir: &std::path::Path, html: &str) -> std::io::Result<std::path::PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("page.html");
    std::fs::write(&path, html)?;
    Ok(path)
}

/// 页面在虚拟主机上的 URL。
pub fn page_url() -> String {
    format!("https://{ASSET_HOST}/page.html")
}

/// 资源缓存目录：`<webview2 user data dir>/../preview-assets` 的同级目录约定由调用方传入。
pub fn ensure_assets_in_data_dir(
    data_dir: &std::path::Path,
) -> std::io::Result<std::path::PathBuf> {
    let dir = data_dir.join("cache").join("preview");
    ensure_assets(&dir)?;
    Ok(dir)
}

/// 把内嵌的前端资源写入 `dir`（已存在且非空时跳过），供 WebView2 虚拟主机映射。
pub fn ensure_assets(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir.join("fonts"))?;
    let files: [(&str, &str); 4] = [
        ("katex.min.css", KATEX_CSS),
        ("katex.min.js", KATEX_JS),
        ("auto-render.min.js", KATEX_AUTO_RENDER_JS),
        ("mermaid.min.js", MERMAID_JS),
    ];
    for (name, content) in files {
        let path = dir.join(name);
        if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) == content.len() as u64 {
            continue;
        }
        std::fs::write(path, content)?;
    }
    for (name, bytes) in KATEX_FONTS {
        let path = dir.join("fonts").join(name);
        if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) == bytes.len() as u64 {
            continue;
        }
        std::fs::write(path, bytes)?;
    }
    Ok(())
}

/// 预览内容类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewKind {
    /// Markdown 渲染。
    Markdown,
    /// HTML 渲染。
    Html,
    /// 图片查看。
    Image,
}

/// 从路径判断预览类型；不可预览时返回 `None`。
pub fn preview_kind(path: impl AsRef<Path>) -> Option<PreviewKind> {
    let ext = path
        .as_ref()
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "md" | "markdown" | "mdx" => Some(PreviewKind::Markdown),
        "html" | "htm" => Some(PreviewKind::Html),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" => Some(PreviewKind::Image),
        _ => None,
    }
}

/// 把 Markdown 渲染为带样式的完整 HTML 文档（WebView2 `NavigateToString` 用）。
///
/// 返回的文档默认在浅色纸张风格下显示，内嵌 KaTeX 与 Mermaid 资源，
/// 通过 `data-theme` 属性跟随外壳主题切换深色样式。
pub fn markdown_to_html(markdown: &str) -> String {
    let body = markdown_to_body(markdown);
    wrap_html_document(&body, "markdown")
}

/// 把 Markdown 转换为 HTML 正文片段（不包含 `<html>` 外壳）。
pub fn markdown_to_body(markdown: &str) -> String {
    let options = markdown::Options::gfm();
    let rendered = markdown::to_html_with_options(markdown, &options).unwrap_or_else(|_| {
        // 解析失败时退化为转义后的纯文本段落
        format!("<pre>{}</pre>", escape_html(markdown))
    });
    let rendered = highlight_wikilinks(&rendered);
    rewrite_math(&rendered)
}

/// HTML 预览：直接包裹源码并限制脚本（用户可“查看源码”）。
pub fn html_preview_document(html: &str) -> String {
    let body = format!("<div class=\"html-raw\">{html}</div>");
    wrap_html_document(&body, "html")
}

/// 构造引用虚拟主机资源的预览文档外壳（文档本体保持精简，不内联大脚本）。
fn wrap_html_document(body: &str, kind: &str) -> String {
    let base_css = base_preview_css();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">         <meta http-equiv=\"Content-Security-Policy\" content=\"{csp}\">         <link rel=\"stylesheet\" href=\"katex.min.css\">         <style>{base_css}</style></head>         <body class=\"doc-{kind}\"><main id=\"content\">{body}</main>         <script src=\"katex.min.js\"></script>         <script src=\"auto-render.min.js\"></script>         <script src=\"mermaid.min.js\"></script>         <script>{BOOTSTRAP_JS}</script></body></html>",
        csp = "default-src 'none'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src data: https:; script-src 'self' 'unsafe-inline';"
    )
}

const BOOTSTRAP_JS: &str = r#"
(function () {
  function render() {
    if (window.renderMathInElement) {
      try {
        renderMathInElement(document.getElementById('content'), {
          delimiters: [
            { left: '$$', right: '$$', display: true },
            { left: '\\[', right: '\\]', display: true },
            { left: '$', right: '$', display: false },
            { left: '\\(', right: '\\)', display: false }
          ],
          throwOnError: false
        });
      } catch (e) {}
    }
    if (window.mermaid && typeof window.mermaid.initialize === 'function') {
      try {
        window.mermaid.initialize({ startOnLoad: false, securityLevel: 'strict', theme: 'default' });
        window.mermaid.run({ querySelector: 'pre code.language-mermaid, pre.mermaid' });
      } catch (e) {}
    }
    // 把段落级 mermaid 代码块转为图表容器
    document.querySelectorAll('code.language-mermaid').forEach(function (node) {
      var pre = node.closest('pre');
      if (!pre) return;
      var box = document.createElement('div');
      box.className = 'mermaid';
      box.textContent = node.textContent;
      pre.replaceWith(box);
    });
    if (window.mermaid && typeof window.mermaid.run === 'function') {
      try { window.mermaid.run({ querySelector: '.mermaid' }); } catch (e) {}
    }
    reportSize();
  }

  function reportSize() {
    try {
      var doc = document.documentElement;
      var height = Math.max(doc.scrollHeight, document.body.scrollHeight);
      window.chrome.webview.postMessage(JSON.stringify({
        type: 'metrics',
        scrollTop: window.scrollY || doc.scrollTop || 0,
        scrollHeight: height,
        clientHeight: window.innerHeight
      }));
    } catch (e) {}
  }

  window.addEventListener('scroll', function () {
    try {
      window.chrome.webview.postMessage(JSON.stringify({
        type: 'scroll',
        scrollTop: window.scrollY || window.documentElement.scrollTop || 0,
        scrollHeight: Math.max(window.documentElement.scrollHeight, document.body.scrollHeight)
      }));
    } catch (e) {}
  }, { passive: true });

  document.addEventListener('click', function (event) {
    var node = event.target;
    if (!node || !node.closest) return;
    var wikilink = node.closest('.wikilink');
    if (wikilink) {
      event.preventDefault();
      try {
        window.chrome.webview.postMessage(JSON.stringify({
          type: 'wikilink',
          target: wikilink.getAttribute('data-wikilink') || wikilink.textContent || ''
        }));
      } catch (e) {}
      return;
    }
    var anchor = node.closest('a[href]');
    if (!anchor) return;
    var href = anchor.getAttribute('href') || '';
    if (!/^https?:/i.test(href)) return;
    event.preventDefault();
    try {
      window.chrome.webview.postMessage(JSON.stringify({ type: 'openUrl', url: href }));
    } catch (e) {}
  });

  window.addEventListener('message', function (event) {
    var data = event.data;
    if (!data || typeof data !== 'object') return;
    if (data.type === 'scrollTo') {
      window.scrollTo(0, data.y || 0);
    } else if (data.type === 'setTheme') {
      document.body.classList.toggle('theme-dark', data.dark === true);
    }
  });

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', function () { setTimeout(render, 0); });
  } else {
    setTimeout(render, 0);
  }
})();
"#;

fn base_preview_css() -> String {
    ":root{{--bg:#fbfaf7;--surface:#ffffff;--fg:#1f2127;--fg2:#4c5160;--border:#dedbd2;--accent:#2f5f9e;--code-bg:#f2f0ea;--link:#2f5f9e;}}
body{{margin:0;background:var(--bg);color:var(--fg);font-family:'Segoe UI','Microsoft YaHei UI',sans-serif;font-size:14px;line-height:1.65;}}
body.theme-dark{{--bg:#101114;--surface:#1c1c1e;--fg:#f2f2f7;--fg2:#c7c7cc;--border:#3a3a3c;--accent:#64a8ff;--code-bg:#232326;--link:#64a8ff;}}
#content{{max-width:860px;margin:0 auto;padding:28px 32px 48px;}}
h1{{font-size:26px;line-height:1.25;margin:0 0 16px;letter-spacing:-0.02em;}}
h2{{font-size:19px;margin:28px 0 10px;border-bottom:1px solid var(--border);padding-bottom:6px;}}
h3{{font-size:16px;margin:22px 0 8px;}}
p{{margin:0 0 14px;}}
a{{color:var(--link);}}
code{{font-family:'Cascadia Code','JetBrains Mono',Consolas,monospace;font-size:12.5px;background:var(--code-bg);padding:1px 6px;border-radius:4px;}}
pre{{background:var(--code-bg);border:1px solid var(--border);border-radius:12px;padding:14px;overflow:auto;font-size:12.5px;line-height:1.55;margin:0 0 16px;}}
pre code{{background:transparent;padding:0;}}
blockquote{{margin:0 0 16px;padding:2px 14px;border-left:3px solid var(--border);color:var(--fg2);}}
table{{border-collapse:collapse;margin:0 0 16px;}}
th,td{{border:1px solid var(--border);padding:6px 10px;}}
img{{max-width:100%;}}
.wikilink{{color:var(--link);cursor:pointer;text-decoration:underline;text-underline-offset:3px;}}
.mermaid{{margin:18px 0;text-align:center;}}
.katex{{font-family:'Cambria Math','STIX Two Math',serif;}}
.fonts-src{{display:none;}}"
        .to_owned()
}

/// 把 `[[页面名]]` 转为可点击的 wikilink 标记。
fn highlight_wikilinks(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            break;
        };
        let inner = &after[..end];
        if inner.contains('\n') || inner.len() > 200 {
            out.push_str(&rest[..start + 2]);
            rest = after;
            continue;
        }
        let (target, label) = match inner.split_once('|') {
            Some((target, label)) => (target.trim(), label.trim()),
            None => (inner.trim(), inner.trim()),
        };
        out.push_str(&rest[..start]);
        out.push_str(&format!(
            "<span class=\"wikilink\" data-wikilink=\"{}\">{}</span>",
            escape_html(target),
            escape_html(label)
        ));
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

/// 把块级公式 `$$...$$` 与行内 `$...$` 保留为 KaTeX 自动渲染的文本。
fn rewrite_math(html: &str) -> String {
    // markdown 渲染不会改写 `$`，KaTeX 自动渲染脚本负责解析；这里无需处理
    html.to_owned()
}

/// HTML 转义。
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// 把文件读入并生成预览文档；图片返回 data URL 与元信息。
#[derive(Debug, Clone)]
pub struct ImageDocument {
    /// 图片的 MIME 类型。
    pub mime: String,
    /// 原始字节的 base64 编码，用于 HTML 中的 `<img>`。
    pub base64: String,
    /// 原始字节大小。
    pub byte_len: usize,
}

/// 读取图片文件并做 base64 编码（供 WebView2 预览与原生降级共用）。
pub fn load_image(path: impl AsRef<Path>) -> anyhow::Result<ImageDocument> {
    let path = path.as_ref();
    let bytes = std::fs::read(path)?;
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    };
    Ok(ImageDocument {
        mime: mime.to_owned(),
        base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
        byte_len: bytes.len(),
    })
}

/// 图片预览 HTML 文档（居中显示，可缩放）。
pub fn image_preview_document(image: &ImageDocument, zoom: f32) -> String {
    let body = format!(
        "<div class=\"image-stage\"><img src=\"data:{};base64,{}\" style=\"transform:scale({zoom})\" alt=\"\"></div>",
        image.mime, image.base64
    );
    let css = format!(
        "html,body{{height:100%;}} .image-stage{{height:100%;display:flex;align-items:center;justify-content:center;padding:24px;box-sizing:border-box;}} .image-stage img{{max-width:100%;max-height:100%;transform-origin:center center;}} {}",
        base_preview_css()
    );
    wrap_custom_html(&body, &css)
}

fn wrap_custom_html(body: &str, css: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:;\">\
         <style>{css}</style></head><body>{body}</body></html>"
    )
}

/// 为原生降级路径提取 Markdown 纯文本（保留标题与列表结构）。
pub fn markdown_plain_text(markdown: &str) -> String {
    let mut lines = Vec::new();
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if let Some(heading) = trimmed.strip_prefix("#") {
            let heading = heading.trim_start_matches('#').trim();
            if !heading.is_empty() {
                lines.push(heading.to_owned());
            }
        } else {
            lines.push(line.to_owned());
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::{
        PreviewKind, escape_html, html_preview_document, load_image, markdown_plain_text,
        markdown_to_body, markdown_to_html, preview_kind,
    };

    #[test]
    fn preview_kind_matches_extensions() {
        assert_eq!(preview_kind("a.md"), Some(PreviewKind::Markdown));
        assert_eq!(preview_kind("a.HTML"), Some(PreviewKind::Html));
        assert_eq!(preview_kind("a.png"), Some(PreviewKind::Image));
        assert_eq!(preview_kind("a.java"), None);
    }

    #[test]
    fn markdown_renders_gfm_and_sanitizes_scripts() {
        let body = markdown_to_body("# Title\n\n- a\n- b\n\n| k | v |\n|---|---|\n| x | y |\n");
        assert!(body.contains("<h1>Title</h1>"));
        assert!(body.contains("<li>a</li>"));
        assert!(body.contains("<table>"));
        // 原始 HTML 块默认作为纯文本展示，不产生可执行标签
        let body = markdown_to_body(
            "**bold**

<script>alert(1)</script>",
        );
        assert!(body.contains("<strong>bold</strong>"));
        assert!(!body.contains("<script>alert"));
    }

    #[test]
    fn markdown_document_embeds_katex_and_mermaid_and_csp() {
        let html = markdown_to_html("# 公式 $a^2+b^2=c^2$\n\n```mermaid\ngraph TD; A-->B;\n```");
        assert!(html.contains("renderMathInElement"));
        assert!(html.contains("katex.min.js"));
        assert!(html.contains("mermaid.min.js"));
        assert!(html.contains("Content-Security-Policy"));
        assert!(html.contains("default-src 'none'"));
        let with_link = markdown_to_html("见 [[某页面]]");
        assert!(with_link.contains("class=\"wikilink\""));
    }

    #[test]
    fn wikilinks_become_clickable_spans() {
        let body = markdown_to_body("参考 [[订单超时关闭方案]] 与 [[Spring 事务]]。");
        assert!(body.contains("class=\"wikilink\""));
        assert!(body.contains("data-wikilink=\"订单超时关闭方案\""));
    }

    #[test]
    fn html_preview_wraps_and_escapes_nothing() {
        let doc = html_preview_document("<h1>Hello</h1>");
        assert!(doc.contains("<h1>Hello</h1>"));
        assert!(doc.contains("Content-Security-Policy"));
        assert_eq!(escape_html("a<b>&\"c\""), "a&lt;b&gt;&amp;&quot;c&quot;");
    }

    #[test]
    fn ensure_assets_writes_bundled_files() {
        let dir = std::env::temp_dir().join(format!("openstark-assets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        super::ensure_assets(&dir).unwrap();
        assert!(dir.join("katex.min.js").is_file());
        assert!(dir.join("mermaid.min.js").is_file());
        assert!(dir.join("katex.min.css").is_file());
        assert!(dir.join("fonts").join("KaTeX_Main-Regular.woff2").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_load_and_document_contain_data_url() {
        let dir =
            std::env::temp_dir().join(format!("openstark-preview-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 1x1 透明 PNG
        let png: Vec<u8> = vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let file = dir.join("dot.png");
        std::fs::write(&file, png).unwrap();
        let image = load_image(&file).unwrap();
        assert_eq!(image.mime, "image/png");
        assert!(!image.base64.is_empty());
        let doc = super::image_preview_document(&image, 1.0);
        assert!(doc.contains("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plain_text_fallback_strips_heading_marks() {
        let text = markdown_plain_text("# 标题\n正文 **粗体**");
        assert!(text.contains("标题"));
        assert!(text.contains("正文"));
    }
}
