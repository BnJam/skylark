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

/// String literal state carried across lines by `find_end_brace`.
#[derive(Clone, Copy, PartialEq)]
enum Lit {
    None,
    Double,
    Backtick,
    /// Rust raw string with this many `#`s.
    Raw(usize),
}

/// 1-indexed end line of the brace-delimited body opening at or after `start`.
///
/// Skips braces in strings, char literals and `//` comments. Until the body
/// opens, braces inside `(...)`/`[...]` or after `interface`/`struct` belong to
/// the signature (`x interface{}`).
pub fn find_end_brace(lines: &[&str], start: usize) -> usize {
    let (mut depth, mut found) = (0i32, false);
    let (mut nest, mut sig_type) = (0i32, 0i32);
    let mut lit = Lit::None;
    for (i, line) in lines[start..].iter().enumerate() {
        let chars: Vec<char> = line.chars().collect();
        let mut j = 0;
        while j < chars.len() {
            let c = chars[j];
            match lit {
                Lit::Double | Lit::Backtick => {
                    let close = if lit == Lit::Double { '"' } else { '`' };
                    if c == '\\' {
                        j += 2;
                        continue;
                    }
                    if c == close {
                        lit = Lit::None;
                    }
                    j += 1;
                    continue;
                }
                Lit::Raw(h) => {
                    if c == '"' && chars[j + 1..].iter().take_while(|&&x| x == '#').count() >= h {
                        lit = Lit::None;
                        j += 1 + h;
                    } else {
                        j += 1;
                    }
                    continue;
                }
                Lit::None => {}
            }
            match c {
                '/' if chars.get(j + 1) == Some(&'/') => break,
                '"' => {
                    lit = Lit::Double;
                    j += 1;
                    continue;
                }
                '`' => {
                    lit = Lit::Backtick;
                    j += 1;
                    continue;
                }
                'r' if j == 0 || !(chars[j - 1].is_alphanumeric() || chars[j - 1] == '_') => {
                    let h = chars[j + 1..].iter().take_while(|&&x| x == '#').count();
                    if chars.get(j + 1 + h) == Some(&'"') {
                        lit = Lit::Raw(h);
                        j += 2 + h;
                        continue;
                    }
                }
                '\'' => {
                    // Char literal ('x', '\n', '\u{7f}'); otherwise a lifetime or label.
                    let close = if chars.get(j + 1) == Some(&'\\') {
                        chars[j + 2..]
                            .iter()
                            .take(10)
                            .position(|&x| x == '\'')
                            .map(|p| j + 2 + p)
                    } else if chars.get(j + 2) == Some(&'\'') {
                        Some(j + 2)
                    } else {
                        None
                    };
                    j = close.map_or(j + 1, |e| e + 1);
                    continue;
                }
                _ => {}
            }
            if !found {
                match c {
                    '(' | '[' => nest += 1,
                    ')' | ']' => nest -= 1,
                    '{' | '}' if nest > 0 => {}
                    '{' if sig_type > 0
                        || ends_with_type_keyword(&chars[..j].iter().collect::<String>()) =>
                    {
                        sig_type += 1
                    }
                    '}' if sig_type > 0 => sig_type -= 1,
                    '{' => {
                        depth = 1;
                        found = true;
                    }
                    _ => {}
                }
            } else if c == '{' {
                depth += 1;
            } else if c == '}' {
                depth -= 1;
                if depth == 0 {
                    return start + i + 1;
                }
            }
            j += 1;
        }
    }
    lines.len()
}

fn ends_with_type_keyword(prefix: &str) -> bool {
    let p = prefix.trim_end();
    ["interface", "struct"].iter().any(|kw| {
        p.strip_suffix(kw)
            .is_some_and(|rest| !rest.ends_with(|c: char| c.is_alphanumeric() || c == '_'))
    })
}

/// True when the file header carries a generated-code marker.
pub fn is_generated(lines: &[&str]) -> bool {
    lines.iter().take(20).any(|l| {
        (l.contains("Code generated") && l.contains("DO NOT EDIT")) || l.contains("@generated")
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    fn end(src: &str) -> usize {
        let lines: Vec<&str> = src.lines().collect();
        find_end_brace(&lines, 0)
    }

    #[test]
    fn test_find_end_brace_skips_signature_braces() {
        assert_eq!(end("func f(x interface{}) {\n\ta()\n}\nfunc g() {\n}"), 3);
        assert_eq!(end("func f() interface{} {\n\treturn nil\n}\n"), 3);
        assert_eq!(
            end("func f[T any, PT interface {\n\t*T\n}](xs []T) {\n\tb()\n}\n"),
            5
        );
        assert_eq!(end("function f(a = {}) {\n  b();\n}\n"), 3);
        assert_eq!(end("func f() {}\nfunc g() {\n}"), 1);
    }

    #[test]
    fn test_find_end_brace_skips_literals_and_comments() {
        assert_eq!(end("fn f() {\n    let r = \"\\{[^}]+\";\n}\n"), 3);
        assert_eq!(end("fn f() {\n    let r = r#\"a\"}\"#;\n}\n"), 3);
        assert_eq!(end("fn f<'a>(x: &'a str) {\n    let c = '}';\n}\n"), 3);
        assert_eq!(end("func f() {\n\ts := `}\n}`\n\t// }\n}\n"), 5);
    }
}
