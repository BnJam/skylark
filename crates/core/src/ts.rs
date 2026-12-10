use std::collections::HashMap;
use std::fs;
use std::path::Path;
use tree_sitter::{Language, Node, Parser, Query, QueryCursor};

/// A symbol extracted by tree-sitter from source code.
#[derive(Debug, Clone)]
pub struct TsSymbol {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub start_line: usize, // 1-indexed
    pub end_line: usize,   // 1-indexed
    pub signature: Option<String>,
}

/// Extract symbols from `path` using an embedded `.scm` query.
/// Returns `Ok(vec![])` for unsupported file types; propagates I/O errors.
pub fn symbols(path: &Path) -> crate::Result<Vec<TsSymbol>> {
    let (lang, query_src) = match language_and_query(path) {
        Some(pair) => pair,
        None => return Ok(vec![]),
    };
    let content = fs::read_to_string(path)?;
    let path_str = path.to_string_lossy().into_owned();
    Ok(run_query(&content, &path_str, lang, query_src))
}

/// Like `symbols` but only returns symbols whose `start_line` falls in
/// `[start_line, end_line]` (1-indexed, inclusive). Used by changed-symbols.
pub fn symbols_in_range(
    path: &Path,
    start_line: usize,
    end_line: usize,
) -> crate::Result<Vec<TsSymbol>> {
    Ok(symbols(path)?
        .into_iter()
        .filter(|s| s.start_line >= start_line && s.start_line <= end_line)
        .collect())
}

// ---------------------------------------------------------------------------
// Internals
// ---------------------------------------------------------------------------

pub(crate) fn language_and_query(path: &Path) -> Option<(Language, &'static str)> {
    let ext = path.extension()?.to_str()?;
    Some(match ext {
        "rs" => (
            tree_sitter_rust::language(),
            include_str!("../../../lib/queries/rust.scm"),
        ),
        "py" => (
            tree_sitter_python::language(),
            include_str!("../../../lib/queries/python.scm"),
        ),
        "js" | "jsx" => (
            tree_sitter_javascript::language(),
            include_str!("../../../lib/queries/javascript.scm"),
        ),
        "ts" => (
            tree_sitter_typescript::language_typescript(),
            include_str!("../../../lib/queries/typescript.scm"),
        ),
        "tsx" => (
            tree_sitter_typescript::language_tsx(),
            include_str!("../../../lib/queries/tsx.scm"),
        ),
        "go" => (
            tree_sitter_go::language(),
            include_str!("../../../lib/queries/go.scm"),
        ),
        "sh" | "bash" => (
            tree_sitter_bash::language(),
            include_str!("../../../lib/queries/bash.scm"),
        ),
        _ => return None,
    })
}

pub(crate) fn kind_priority(k: &str) -> u8 {
    match k {
        "getter" | "setter" | "macro" => 3,
        "function" | "class" | "struct" | "interface" | "enum" => 2,
        "type" | "module" | "const" | "var" => 1,
        _ => 0,
    }
}

struct Entry {
    kind: String,
    end_line: usize,
    priority: u8,
}

fn run_query(content: &str, path: &str, lang: Language, query_src: &str) -> Vec<TsSymbol> {
    let mut parser = Parser::new();
    if parser.set_language(&lang).is_err() {
        return vec![];
    }
    let Some(tree) = parser.parse(content, None) else {
        return vec![];
    };
    let Ok(query) = Query::new(&lang, query_src) else {
        return vec![];
    };

    let names = query.capture_names(); // &[String] in tree-sitter 0.21
    let mut cursor = QueryCursor::new();

    // (path, name, start_line) → Entry; `order` preserves first-seen insertion order.
    let mut order: Vec<(String, usize)> = Vec::new(); // (name, start_line)
    let mut map: HashMap<(String, usize), Entry> = HashMap::new();

    for m in cursor.matches(&query, tree.root_node(), content.as_bytes()) {
        let mut name_text: Option<String> = None;
        let mut def_kind: Option<String> = None;
        let mut def_start: Option<usize> = None;
        let mut def_end: Option<usize> = None;

        for cap in m.captures {
            let cap_name: &str = names[cap.index as usize];
            let node = cap.node;

            if cap_name == "name" {
                if let Ok(t) = node.utf8_text(content.as_bytes()) {
                    name_text = Some(t.to_owned());
                }
            } else if let Some(kind_str) = cap_name.strip_prefix("definition.") {
                def_kind = Some(kind_str.to_owned());
                def_start = Some(node.start_position().row + 1);
                def_end = Some(node.end_position().row + 1);
            }
        }

        if let (Some(name), Some(kind), Some(start), Some(end)) =
            (name_text, def_kind, def_start, def_end)
        {
            if name.is_empty() {
                continue;
            }
            let prio = kind_priority(&kind);
            let key = (name.clone(), start);

            let entry = map.entry(key.clone()).or_insert_with(|| {
                order.push(key.clone());
                Entry {
                    kind: String::new(),
                    end_line: end,
                    priority: 0,
                }
            });

            if entry.kind.is_empty() || prio > entry.priority {
                entry.kind = kind;
                entry.end_line = end;
                entry.priority = prio;
            }
        }
    }

    order
        .into_iter()
        .filter_map(|key| {
            let e = map.remove(&key)?;
            Some(TsSymbol {
                path: path.to_owned(),
                name: key.0,
                kind: e.kind,
                start_line: key.1,
                end_line: e.end_line,
                signature: None,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Signature extraction
// ---------------------------------------------------------------------------

/// Extract parameter+return signatures for all functions/methods in `path`.
/// Returns a map from `(name, start_line)` → raw signature text.
/// The text spans from the start of the parameter list to the end of the
/// return type (inclusive), so it includes any `->` or `:` arrow that
/// appears between them in the source.
pub fn extract_signatures(path: &Path) -> crate::Result<HashMap<(String, usize), String>> {
    let (lang, query_src) = match language_and_signature_query(path) {
        Some(pair) => pair,
        None => return Ok(HashMap::new()),
    };
    let content = fs::read_to_string(path)?;
    Ok(run_signature_query(&content, lang, query_src))
}

fn language_and_signature_query(path: &Path) -> Option<(Language, &'static str)> {
    let ext = path.extension()?.to_str()?;
    Some(match ext {
        "rs" => (
            tree_sitter_rust::language(),
            include_str!("../../../lib/queries/rust_sig.scm"),
        ),
        "go" => (
            tree_sitter_go::language(),
            include_str!("../../../lib/queries/go_sig.scm"),
        ),
        "py" => (
            tree_sitter_python::language(),
            include_str!("../../../lib/queries/python_sig.scm"),
        ),
        "ts" => (
            tree_sitter_typescript::language_typescript(),
            include_str!("../../../lib/queries/typescript_sig.scm"),
        ),
        "tsx" => (
            tree_sitter_typescript::language_tsx(),
            include_str!("../../../lib/queries/typescript_sig.scm"),
        ),
        "js" | "jsx" => (
            tree_sitter_javascript::language(),
            include_str!("../../../lib/queries/javascript_sig.scm"),
        ),
        _ => return None,
    })
}

struct SigCandidate {
    key: (String, usize),
    sig: String,
    has_return: bool,
}

fn run_signature_query(
    content: &str,
    lang: Language,
    query_src: &str,
) -> HashMap<(String, usize), String> {
    let mut parser = Parser::new();
    if parser.set_language(&lang).is_err() {
        return HashMap::new();
    }
    let Some(tree) = parser.parse(content, None) else {
        return HashMap::new();
    };
    let Ok(query) = Query::new(&lang, query_src) else {
        return HashMap::new();
    };

    let names = query.capture_names();
    let mut cursor = QueryCursor::new();
    let mut candidates: Vec<SigCandidate> = Vec::new();

    for m in cursor.matches(&query, tree.root_node(), content.as_bytes()) {
        let mut name_text: Option<String> = None;
        let mut name_line: Option<usize> = None;
        let mut params_range: Option<(usize, usize)> = None;
        let mut return_range: Option<(usize, usize)> = None;

        for cap in m.captures {
            let cap_name: &str = names[cap.index as usize];
            let node = cap.node;
            match cap_name {
                "name" => {
                    name_line = Some(node.start_position().row + 1);
                    name_text = node
                        .utf8_text(content.as_bytes())
                        .ok()
                        .map(|s| s.to_owned());
                }
                "params" => params_range = Some((node.start_byte(), node.end_byte())),
                "return_type" => return_range = Some((node.start_byte(), node.end_byte())),
                _ => {}
            }
        }

        let (Some(name), Some(line), Some((ps, pe))) = (name_text, name_line, params_range) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }

        let sig = match return_range {
            Some((_, re)) => content[ps..re].trim().to_owned(),
            None => content[ps..pe].trim().to_owned(),
        };

        candidates.push(SigCandidate {
            key: (name, line),
            sig,
            has_return: return_range.is_some(),
        });
    }

    // Prefer candidates that include a return type over those that don't.
    let mut result: HashMap<(String, usize), String> = HashMap::new();
    for c in candidates.iter().filter(|c| c.has_return) {
        result.insert(c.key.clone(), c.sig.clone());
    }
    for c in candidates.iter().filter(|c| !c.has_return) {
        result.entry(c.key.clone()).or_insert_with(|| c.sig.clone());
    }
    result
}

// ---------------------------------------------------------------------------
// Token normalisation for clone detection
// ---------------------------------------------------------------------------
// Token extraction
// ---------------------------------------------------------------------------

/// Token sequences for each `(start_line, end_line)` range (1-indexed, inclusive),
/// parsing the file once.
///
/// With `normalize`, identifiers become "VAR" and literals "LIT"; otherwise raw
/// leaf text is kept. Comments are skipped. Unsupported file types yield empty vecs.
pub fn range_tokens(
    path: &Path,
    ranges: &[(usize, usize)],
    normalize: bool,
) -> crate::Result<Vec<Vec<String>>> {
    let empty = || vec![Vec::new(); ranges.len()];
    let (lang, _) = match language_and_query(path) {
        Some(p) => p,
        None => return Ok(empty()),
    };
    let content = fs::read_to_string(path)?;
    let bytes = content.as_bytes();

    let mut parser = Parser::new();
    if parser.set_language(&lang).is_err() {
        return Ok(empty());
    }
    let Some(tree) = parser.parse(&content, None) else {
        return Ok(empty());
    };

    let mut line_starts = vec![0usize];
    line_starts.extend(content.match_indices('\n').map(|(i, _)| i + 1));
    let offset = |line_idx: usize| line_starts.get(line_idx).copied().unwrap_or(content.len());

    Ok(ranges
        .iter()
        .map(|&(start_line, end_line)| {
            let mut tokens = Vec::new();
            collect_tokens(
                tree.root_node(),
                bytes,
                offset(start_line.saturating_sub(1)),
                offset(end_line),
                normalize,
                &mut tokens,
            );
            tokens
        })
        .collect())
}

fn node_label(node: Node, source: &[u8], normalize: bool) -> String {
    if !node.is_named() {
        return node.kind().to_owned(); // anonymous: kind == literal text
    }
    if normalize {
        match node.kind() {
            "identifier"
            | "type_identifier"
            | "field_identifier"
            | "shorthand_property_identifier"
            | "property_identifier"
            | "namespace_identifier" => return "VAR".to_owned(),

            "integer_literal"
            | "float_literal"
            | "char_literal"
            | "string_literal"
            | "raw_string_literal"
            | "string_content"
            | "integer"
            | "float"
            | "string"
            | "int_literal"
            | "imaginary_literal"
            | "rune_literal"
            | "interpreted_string_literal"
            | "number"
            | "boolean_literal"
            | "true"
            | "false"
            | "null"
            | "undefined"
            | "nil"
            | "none" => return "LIT".to_owned(),

            _ => {}
        }
    } else if node.child_count() == 0 {
        // Raw mode: emit actual source text for leaf named nodes
        if let Ok(text) = node.utf8_text(source) {
            return text.to_owned();
        }
    }
    node.kind().to_owned()
}

fn collect_tokens(
    node: Node,
    source: &[u8],
    start_byte: usize,
    end_byte: usize,
    normalize: bool,
    out: &mut Vec<String>,
) {
    if node.end_byte() <= start_byte || node.start_byte() >= end_byte {
        return;
    }
    if node.is_extra() {
        return;
    }

    if node.child_count() == 0 {
        out.push(node_label(node, source, normalize));
    } else {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            collect_tokens(child, source, start_byte, end_byte, normalize, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn test_kind_priority_getter_setter_macro() {
        assert_eq!(kind_priority("getter"), 3);
        assert_eq!(kind_priority("setter"), 3);
        assert_eq!(kind_priority("macro"), 3);
    }

    #[test]
    fn test_kind_priority_function_class_interface_enum() {
        assert_eq!(kind_priority("function"), 2);
        assert_eq!(kind_priority("class"), 2);
        assert_eq!(kind_priority("struct"), 2);
        assert_eq!(kind_priority("interface"), 2);
        assert_eq!(kind_priority("enum"), 2);
    }

    #[test]
    fn test_go_type_kinds() {
        let src = "package p\ntype S struct{}\ntype I interface{}\ntype A int\n";
        let syms = run_query(
            src,
            "p.go",
            tree_sitter_go::language(),
            include_str!("../../../lib/queries/go.scm"),
        );
        let kinds: Vec<(&str, &str)> = syms
            .iter()
            .map(|s| (s.name.as_str(), s.kind.as_str()))
            .collect();
        assert_eq!(
            kinds,
            vec![("S", "struct"), ("I", "interface"), ("A", "type")]
        );
    }

    #[test]
    fn test_kind_priority_type_module_const_var() {
        assert_eq!(kind_priority("type"), 1);
        assert_eq!(kind_priority("module"), 1);
        assert_eq!(kind_priority("const"), 1);
        assert_eq!(kind_priority("var"), 1);
    }

    #[test]
    fn test_kind_priority_unknown_kind() {
        assert_eq!(kind_priority("unknown"), 0);
        assert_eq!(kind_priority(""), 0);
        assert_eq!(kind_priority("something_else"), 0);
    }

    #[test]
    fn test_language_and_query_supported_extensions() {
        // Test Rust
        let result = language_and_query(Path::new("test.rs"));
        assert!(result.is_some());
        let (lang, _) = result.unwrap();
        // Just verify we got a language back
        assert!(!format!("{:?}", lang).is_empty());

        // Test Python
        let result = language_and_query(Path::new("test.py"));
        assert!(result.is_some());

        // Test JavaScript
        let result = language_and_query(Path::new("test.js"));
        assert!(result.is_some());

        // Test JSX
        let result = language_and_query(Path::new("test.jsx"));
        assert!(result.is_some());

        // Test TypeScript
        let result = language_and_query(Path::new("test.ts"));
        assert!(result.is_some());

        // Test TSX
        let result = language_and_query(Path::new("test.tsx"));
        assert!(result.is_some());

        // Test Go
        let result = language_and_query(Path::new("test.go"));
        assert!(result.is_some());

        // Test Bash
        let result = language_and_query(Path::new("test.sh"));
        assert!(result.is_some());

        let result = language_and_query(Path::new("test.bash"));
        assert!(result.is_some());
    }

    #[test]
    fn test_language_and_query_unsupported_extensions() {
        assert!(language_and_query(Path::new("test.c")).is_none());
        assert!(language_and_query(Path::new("test.java")).is_none());
        assert!(language_and_query(Path::new("test.txt")).is_none());
        assert!(language_and_query(Path::new("test")).is_none());
        assert!(language_and_query(Path::new("")).is_none());
    }

    #[test]
    fn test_language_and_query_with_path_with_directories() {
        let result = language_and_query(Path::new("/home/user/project/src/main.rs"));
        assert!(result.is_some());

        let result = language_and_query(Path::new("relative/path/to/file.py"));
        assert!(result.is_some());
    }

    #[test]
    fn test_symbols_in_range_no_symbols() {
        // Create a temporary file with no parseable content
        // For this test, we'll use an unsupported extension which returns empty vec
        let result = symbols_in_range(Path::new("test.txt"), 1, 10);
        assert!(result.is_ok());
        assert!(result.unwrap().is_empty());
    }

    #[test]
    fn test_tssymbol_construction() {
        let symbol = TsSymbol {
            path: "test.rs".to_string(),
            name: "main".to_string(),
            kind: "function".to_string(),
            start_line: 10,
            end_line: 20,
            signature: None,
        };

        assert_eq!(symbol.path, "test.rs");
        assert_eq!(symbol.name, "main");
        assert_eq!(symbol.kind, "function");
        assert_eq!(symbol.start_line, 10);
        assert_eq!(symbol.end_line, 20);
    }

    #[test]
    fn test_kind_priority_ordering() {
        // Higher priority should have higher number
        assert!(kind_priority("function") > kind_priority("type"));
        assert!(kind_priority("getter") > kind_priority("function"));
        assert!(kind_priority("type") > kind_priority("unknown"));
    }
}
