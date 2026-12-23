//! 符号大纲：按语言从文本中提取类、方法、标题等符号，供侧栏大纲面板使用。

use openstark_editor_core::LanguageKind;

/// 符号类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    /// 类 / 接口 / 枚举 / 结构体。
    Class,
    /// 方法 / 函数。
    Method,
    /// 字段 / 变量 / 常量。
    Field,
    /// 标题（Markdown）。
    Heading,
    /// 章节 / 选择器 / 键。
    Key,
}

impl SymbolKind {
    /// 行首标记字符。
    pub fn marker(self) -> &'static str {
        match self {
            SymbolKind::Class => "C",
            SymbolKind::Method => "m",
            SymbolKind::Field => "f",
            SymbolKind::Heading => "H",
            SymbolKind::Key => "k",
        }
    }
}

/// 一个符号。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// 名称。
    pub name: String,
    /// 类型。
    pub kind: SymbolKind,
    /// 行号（0 起）。
    pub line: usize,
    /// 缩进层级（用于树形展示）。
    pub depth: usize,
}

/// 从文本提取符号列表。
pub fn extract(language: LanguageKind, text: &str) -> Vec<Symbol> {
    match language {
        LanguageKind::Markdown => extract_markdown(text),
        LanguageKind::Java => extract_java(text),
        LanguageKind::TypeScript | LanguageKind::JavaScript => extract_script(text),
        LanguageKind::Json | LanguageKind::Yaml | LanguageKind::Toml => extract_keys(text),
        LanguageKind::Html | LanguageKind::Xml => extract_tags(text),
        LanguageKind::Css => extract_css(text),
        LanguageKind::Plain => Vec::new(),
    }
}

fn indent_level(line: &str) -> usize {
    let mut width = 0usize;
    for ch in line.chars() {
        match ch {
            ' ' => width += 1,
            '\t' => width += 4,
            _ => break,
        }
    }
    width / 4
}

fn extract_markdown(text: &str) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    let mut in_code = false;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('#') {
            let hashes = 1 + rest.chars().take_while(|c| *c == '#').count();
            let title = trimmed[hashes..].trim();
            if !title.is_empty() && hashes <= 6 {
                symbols.push(Symbol {
                    name: title.to_owned(),
                    kind: SymbolKind::Heading,
                    line: index,
                    depth: hashes.saturating_sub(1),
                });
            }
        }
    }
    symbols
}

fn extract_java(text: &str) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    let control = [
        "if",
        "for",
        "while",
        "switch",
        "catch",
        "return",
        "new",
        "else",
        "try",
        "synchronized",
    ];
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('*') {
            continue;
        }
        let depth = indent_level(line);
        if let Some(name) = type_name(trimmed, &["class", "interface", "enum", "record"]) {
            symbols.push(Symbol {
                name,
                kind: SymbolKind::Class,
                line: index,
                depth: depth.min(2),
            });
            continue;
        }
        if let Some(paren) = trimmed.find('(') {
            let before = trimmed[..paren].trim();
            let head: Vec<&str> = before.split_whitespace().collect();
            if let Some(last) = head.last()
                && !control.contains(last)
                && !trimmed.starts_with("return")
                && trimmed.ends_with('{')
            {
                let name = last.replace("throws", "");
                if !name.is_empty() && !name.contains('=') {
                    symbols.push(Symbol {
                        name,
                        kind: SymbolKind::Method,
                        line: index,
                        depth: depth.min(2),
                    });
                    continue;
                }
            }
        }
    }
    symbols
}

fn extract_script(text: &str) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('*') {
            continue;
        }
        let depth = indent_level(line);
        if let Some(name) = type_name(trimmed, &["class"]) {
            symbols.push(Symbol {
                name,
                kind: SymbolKind::Class,
                line: index,
                depth: depth.min(2),
            });
            continue;
        }
        let stripped = trimmed
            .strip_prefix("export ")
            .unwrap_or(trimmed)
            .strip_prefix("async ")
            .unwrap_or(trimmed);
        if let Some(rest) = stripped.strip_prefix("function ") {
            if let Some(name) = rest.split('(').next().map(str::trim)
                && !name.is_empty()
            {
                symbols.push(Symbol {
                    name: name.to_owned(),
                    kind: SymbolKind::Method,
                    line: index,
                    depth: depth.min(2),
                });
            }
            continue;
        }
        for prefix in ["const ", "let ", "var ", "interface ", "type ", "enum "] {
            if let Some(rest) = stripped.strip_prefix(prefix) {
                let name = rest
                    .split([':', '=', '(', '{', '<'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if !name.is_empty() && !name.contains(' ') {
                    let kind = if prefix.contains("interface")
                        || prefix.contains("type")
                        || prefix.contains("enum")
                    {
                        SymbolKind::Class
                    } else if rest.contains("=>") || rest.contains("function") {
                        SymbolKind::Method
                    } else {
                        SymbolKind::Field
                    };
                    symbols.push(Symbol {
                        name: name.to_owned(),
                        kind,
                        line: index,
                        depth: depth.min(2),
                    });
                }
                break;
            }
        }
    }
    symbols
}

fn extract_keys(text: &str) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }
        let depth = indent_level(line).min(3);
        if let Some(name) = trimmed
            .strip_prefix('"')
            .and_then(|rest| rest.find('"').map(|end| rest[..end].to_owned()))
        {
            if trimmed.contains(':') {
                symbols.push(Symbol {
                    name,
                    kind: SymbolKind::Key,
                    line: index,
                    depth,
                });
            }
            continue;
        }
        if let Some(pos) = trimmed.find(':') {
            let name = trimmed[..pos].trim().trim_matches('"');
            if !name.is_empty() && !name.contains(' ') {
                let kind = if trimmed.ends_with(':') {
                    SymbolKind::Key
                } else {
                    SymbolKind::Field
                };
                symbols.push(Symbol {
                    name: name.to_owned(),
                    kind,
                    line: index,
                    depth,
                });
            }
        } else if let Some(pos) = trimmed.find('=') {
            let name = trimmed[..pos].trim().trim_matches('"');
            if !name.is_empty() && !name.contains(' ') && !name.contains('.') {
                symbols.push(Symbol {
                    name: name.to_owned(),
                    kind: SymbolKind::Key,
                    line: index,
                    depth,
                });
            }
        }
    }
    symbols
}

fn extract_tags(text: &str) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        let depth = indent_level(line).min(3);
        let candidates: [(&str, &str); 6] = [
            ("id=\"", "\""),
            ("id='", "'"),
            ("<h1", ">"),
            ("<h2", ">"),
            ("<h3", ">"),
            ("<section", ">"),
        ];
        let _ = candidates;
        if let Some(start) = trimmed.find("id=\"") {
            let rest = &trimmed[start + 4..];
            if let Some(end) = rest.find('"') {
                let name = &rest[..end];
                if !name.is_empty() {
                    symbols.push(Symbol {
                        name: name.to_owned(),
                        kind: SymbolKind::Key,
                        line: index,
                        depth,
                    });
                }
            }
        } else if let Some(start) = trimmed
            .find("<h1")
            .or_else(|| trimmed.find("<h2"))
            .or_else(|| trimmed.find("<h3"))
        {
            let rest = &trimmed[start..];
            let tag_len =
                if rest.starts_with("<h1") || rest.starts_with("<h2") || rest.starts_with("<h3") {
                    3
                } else {
                    0
                };
            let rest = &rest[tag_len..];
            if let Some(open) = rest.find('>') {
                let text = rest[open + 1..].split('<').next().unwrap_or("").trim();
                if !text.is_empty() {
                    symbols.push(Symbol {
                        name: text.to_owned(),
                        kind: SymbolKind::Heading,
                        line: index,
                        depth,
                    });
                }
            }
        }
    }
    symbols
}

fn extract_css(text: &str) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    let mut depth = 0usize;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.ends_with('{') {
            let selector = trimmed.trim_end_matches('{').trim();
            if !selector.is_empty() && !selector.starts_with('@') {
                symbols.push(Symbol {
                    name: selector.to_owned(),
                    kind: SymbolKind::Key,
                    line: index,
                    depth: depth.min(3),
                });
            }
            depth += 1;
        } else if trimmed.starts_with('}') {
            depth = depth.saturating_sub(1);
        }
    }
    symbols
}

fn type_name(line: &str, keywords: &[&str]) -> Option<String> {
    for keyword in keywords {
        let marker = format!("{keyword} ");
        if let Some(pos) = line.find(&marker) {
            let rest = line[pos + marker.len()..].trim_start();
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
                .collect();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{SymbolKind, extract};
    use openstark_editor_core::LanguageKind;

    #[test]
    fn markdown_headings_have_levels() {
        let text = "# 标题一\n\n正文\n## 二级\n```\n# 代码里的井号\n```\n";
        let symbols = extract(LanguageKind::Markdown, text);
        assert_eq!(symbols.len(), 2);
        assert_eq!(symbols[0].name, "标题一");
        assert_eq!(symbols[0].depth, 0);
        assert_eq!(symbols[1].name, "二级");
        assert_eq!(symbols[1].depth, 1);
    }

    #[test]
    fn java_extracts_class_and_methods() {
        let text = "public class OrderService extends Base {\n    private int count;\n    public void close(Order o) {\n        if (o != null) {\n        }\n    }\n    private String name() {\n        return \"x\";\n    }\n}\n";
        let symbols = extract(LanguageKind::Java, text);
        assert!(
            symbols
                .iter()
                .any(|s| s.name == "OrderService" && s.kind == SymbolKind::Class)
        );
        assert!(
            symbols
                .iter()
                .any(|s| s.name == "close" && s.kind == SymbolKind::Method)
        );
        assert!(
            symbols
                .iter()
                .any(|s| s.name == "name" && s.kind == SymbolKind::Method)
        );
        assert!(!symbols.iter().any(|s| s.name == "if"));
    }

    #[test]
    fn typescript_extracts_function_and_const() {
        let text = "export class App {\n}\nexport async function loadData() {\n}\nconst handler = () => {};\n";
        let symbols = extract(LanguageKind::TypeScript, text);
        let names: Vec<&str> = symbols.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"App"));
        assert!(names.contains(&"loadData"));
        assert!(names.contains(&"handler"));
    }

    #[test]
    fn json_and_css_extract_keys_and_selectors() {
        let json = "{\n  \"name\": \"openstark\",\n  \"version\": \"0.1.0\"\n}\n";
        let symbols = extract(LanguageKind::Json, json);
        assert!(symbols.iter().any(|s| s.name == "name"));
        assert!(symbols.iter().any(|s| s.name == "version"));

        let css = ".a {\n  color: red;\n}\n#b {\n  margin: 0;\n}\n";
        let symbols = extract(LanguageKind::Css, css);
        assert_eq!(symbols.len(), 2);
        assert_eq!(symbols[0].name, ".a");
        assert_eq!(symbols[1].name, "#b");
    }
}
