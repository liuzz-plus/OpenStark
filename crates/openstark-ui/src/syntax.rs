//! 语法高亮语言注册（tree-sitter）。
//!
//! gpui-component 内置了 Java、TypeScript/JavaScript、HTML/CSS、JSON、Markdown、
//! YAML、TOML 的语法与高亮查询；XML 由本模块注册。

use gpui_component::highlighter::{GrammarConfig, LanguageRegistry};
use tree_sitter::Language;

/// 注册额外的 tree-sitter 语言（当前为 XML）。
pub fn register_extra_languages() {
    let registry = LanguageRegistry::singleton();
    if registry.language("xml").is_some() {
        return;
    }
    let language = Language::new(tree_sitter_xml::LANGUAGE_XML);
    let config = GrammarConfig::new(
        "xml",
        language,
        Vec::new(),
        tree_sitter_xml::XML_HIGHLIGHT_QUERY,
        "",
        "",
    );
    registry.register("xml", &config);
}
