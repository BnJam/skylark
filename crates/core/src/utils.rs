use regex::Regex;
use std::sync::OnceLock;

pub fn normalized_path(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[derive(Debug, Clone, Copy)]
pub enum Lang {
    Rust,
    Go,
    Python,
    Bash,
    JsTs,
}

impl Lang {
    pub fn detect(path: &std::path::Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "rs" => Some(Lang::Rust),
            "go" => Some(Lang::Go),
            "py" => Some(Lang::Python),
            "sh" | "bash" => Some(Lang::Bash),
            "js" | "jsx" | "ts" | "tsx" => Some(Lang::JsTs),
            _ => None,
        }
    }
}

pub fn find_end_brace(lines: &[&str], start: usize) -> usize {
    let (mut depth, mut found) = (0i32, false);
    for (i, line) in lines[start..].iter().enumerate() {
        for ch in line.chars() {
            match ch {
                '{' => {
                    depth += 1;
                    found = true;
                }
                '}' if found => {
                    depth -= 1;
                    if depth == 0 {
                        return start + i + 1;
                    }
                }
                _ => {}
            }
        }
    }
    lines.len()
}

pub fn find_end_indent(lines: &[&str], start: usize) -> usize {
    if start + 1 >= lines.len() {
        return start + 1;
    }
    let base = lines[start].len() - lines[start].trim_start().len();
    let mut last = start + 1;
    for (i, line) in lines[start + 1..].iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if line.len() - line.trim_start().len() <= base {
            return last;
        }
        last = start + 2 + i;
    }
    last
}

pub fn branch_re() -> &'static Regex {
    static PAT: OnceLock<Regex> = OnceLock::new();
    PAT.get_or_init(|| {
        Regex::new(
            r"\b(if|elif|for|foreach|while|case|catch|rescue|except|unless|when|until)\b|&&|\|\|",
        )
        .expect("static branch_re pattern literal")
    })
}

pub fn branch_count(body: &str) -> usize {
    branch_re().find_iter(body).count()
}

pub const SYMBOL_PATTERN: &str = r#"(^\s*(pub(\s*\([^)]*\))?\s+)?(async\s+)?(fn|function|def|class|struct|enum|trait|impl|type|interface|func)\s+\w+)|(^\w[\w:]*\s*\(\s*\)\s*\{)"#;

pub fn symbol_kind(text: &str) -> &'static str {
    let t = text.trim();
    if t.contains("fn ") || t.contains("func ") || t.contains("function ") || t.contains("def ") {
        "function"
    } else if t.contains("class ")
        || t.contains("struct ")
        || t.contains("enum ")
        || t.contains("trait ")
        || t.contains("interface ")
    {
        "type"
    } else if t.contains("impl ") {
        "impl"
    } else {
        "symbol"
    }
}

pub fn extract_name(text: &str) -> &str {
    let t = text.trim();
    for kw in &[
        "fn ",
        "func ",
        "function ",
        "def ",
        "class ",
        "struct ",
        "enum ",
        "trait ",
        "impl ",
        "interface ",
        "type ",
    ] {
        if let Some(pos) = t.find(kw) {
            let after = t[pos + kw.len()..].trim_start();
            let end = after
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(after.len());
            return &after[..end];
        }
    }
    t.split_whitespace().next().unwrap_or(t)
}
