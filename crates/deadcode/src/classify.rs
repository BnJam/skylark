use regex::Regex;
use skylark_core::ts;
use std::collections::HashMap;

/// Compiled entry-point regex set. Built once at startup from the built-in
/// framework-aware patterns and any user-supplied `--entry-regex` / `--entry-file`
/// patterns. A function whose name matches any entry pattern is never reported
/// as dead.
#[derive(Debug)]
pub struct EntryPatterns {
    patterns: Vec<Regex>,
}

impl EntryPatterns {
    fn empty() -> Self {
        Self {
            patterns: Vec::new(),
        }
    }

    fn push(&mut self, src: &str) -> Result<(), String> {
        let re = Regex::new(src).map_err(|e| format!("invalid entry-regex {src:?}: {e}"))?;
        self.patterns.push(re);
        Ok(())
    }

    fn is_match(&self, name: &str) -> bool {
        self.patterns.iter().any(|re| re.is_match(name))
    }
}

/// Built-in framework-aware entry-point patterns. These cover the most common
/// HTTP-handler / CLI-registration idioms across major frameworks. A name match
/// alone is a heuristic — false positives are preferable to false negatives
/// here (the user can always disable them via `--no-framework-patterns`).
const FRAMEWORK_ENTRY_PATTERNS: &[&str] = &[
    // Rust
    r"^axum_handler_\w+$",
    r"^handler_\w+$",
    // Go net/http & gin/echo
    r"^Handler$", // Go conventions are TitleCase; this is a coarse heuristic
    // Python Flask/FastAPI/Django
    r"^view_\w+$",
    r"^urlpatterns_\w+$",
    // JS/TS Express/Hono/Fastify
    r"^handle\w+$",
    // React class-component lifecycle
    r"^(componentDid(Mount|Update|Catch)|componentWillUnmount|shouldComponentUpdate|getDerivedState(FromProps|FromError)|getSnapshotBeforeUpdate)$",
];

/// Compile the entry-point regex set from user-supplied patterns, an optional
/// `--entry-file`, and (optionally) the built-in framework-aware patterns.
pub fn compile_entry_regexes(
    user_regexes: &[String],
    entry_file: &Option<std::path::PathBuf>,
    include_framework_patterns: bool,
) -> Result<EntryPatterns, String> {
    let mut out = EntryPatterns::empty();
    if include_framework_patterns {
        for src in FRAMEWORK_ENTRY_PATTERNS {
            out.push(src)?;
        }
    }
    if let Some(path) = entry_file {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read --entry-file {}: {e}", path.display()))?;
        for (lineno, line) in content.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            out.push(trimmed)
                .map_err(|e| format!("{e} (line {})", lineno + 1))?;
        }
    }
    for src in user_regexes {
        out.push(src)?;
    }
    Ok(out)
}

/// Decide whether a function/method symbol is a dead-code candidate. Treats
/// `fan_in` as the count of distinct call sites into the symbol; `fan_in` is
/// sourced from `callgraph::build_graph` so a single scan produces both the
/// callgraph record and the dead-code-out decision.
pub fn is_dead_candidate(
    sym: &ts::TsSymbol,
    include_exported: bool,
    fan_in: &HashMap<String, usize>,
    entry_patterns: &EntryPatterns,
) -> bool {
    if is_plain_entry_point(sym) {
        return false;
    }
    if entry_patterns.is_match(&sym.name) {
        return false;
    }
    if is_test_function(sym) {
        return false;
    }
    if !include_exported && is_exported(sym) {
        return false;
    }
    let refs = fan_in.get(sym.name.as_str()).copied().unwrap_or(0);
    refs == 0
}

/// Built-in entry points: `main` only. Framework entry points are handled by
/// `entry_patterns`; this function covers the universal language-agnostic case.
fn is_plain_entry_point(sym: &ts::TsSymbol) -> bool {
    matches!(sym.name.as_str(), "main")
}

fn is_test_function(sym: &ts::TsSymbol) -> bool {
    let name = sym.name.as_str();
    if name.starts_with("Test") || name.starts_with("Benchmark") || name.starts_with("Example") {
        return true;
    }
    if name.starts_with("test_") {
        return true;
    }
    if name == "setUp" || name == "tearDown" {
        return true;
    }
    if sym.path.contains("/tests/")
        || sym.path.contains("/test/")
        || sym.path.contains("_test.")
        || sym.path.contains(".test.")
        || sym.path.contains(".spec.")
        || sym.path.ends_with("test.rs")
    {
        return true;
    }
    false
}

fn is_exported(sym: &ts::TsSymbol) -> bool {
    let first = sym.name.chars().next().unwrap_or('_');
    first.is_uppercase() || first == '_'
}

/// `pub` (Rust) or `export` (JS/TS) on the definition line.
pub fn declared_public(sym: &ts::TsSymbol, contents: &HashMap<String, String>) -> bool {
    let Some(line) = contents
        .get(&sym.path)
        .and_then(|c| c.lines().nth(sym.start_line.saturating_sub(1)))
    else {
        return false;
    };
    let t = line.trim_start();
    t.starts_with("export ") || t.starts_with("pub ")
}

/// Rust function annotated `#[test]` (or `#[tokio::test]` etc.).
pub fn has_test_attribute(sym: &ts::TsSymbol, contents: &HashMap<String, String>) -> bool {
    let Some(content) = contents.get(&sym.path) else {
        return false;
    };
    let lines: Vec<&str> = content
        .lines()
        .take(sym.start_line.saturating_sub(1))
        .collect();
    lines
        .iter()
        .rev()
        .map(|l| l.trim())
        .take_while(|l| l.starts_with("#[") || l.starts_with("///") || l.is_empty())
        .any(|l| l.starts_with("#[") && l.contains("test]"))
}

/// Sort dead candidates by (path, start_line) — deterministic output order.
pub fn sort_dead_candidates(dead: Vec<&ts::TsSymbol>) -> Vec<&ts::TsSymbol> {
    let mut v = dead;
    v.sort_by(|a, b| a.path.cmp(&b.path).then(a.start_line.cmp(&b.start_line)));
    v
}

pub fn to_rg_type(ft: &str) -> String {
    match ft {
        "rs" => "rust",
        "py" => "py",
        "ts" | "tsx" => "ts",
        "js" | "jsx" => "js",
        "sh" | "bash" => "sh",
        other => other,
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use skylark_core::ts::TsSymbol;
    use std::collections::HashMap;

    fn sym(name: &str, path: &str) -> TsSymbol {
        TsSymbol {
            path: path.to_owned(),
            name: name.to_owned(),
            kind: "function".to_owned(),
            start_line: 1,
            end_line: 10,
            signature: None,
        }
    }

    fn empty_entries() -> EntryPatterns {
        EntryPatterns::empty()
    }

    fn fan_in_with(names: &[(&str, usize)]) -> HashMap<String, usize> {
        names
            .iter()
            .cloned()
            .map(|(n, c)| (n.to_owned(), c))
            .collect()
    }

    // --- is_plain_entry_point & is_test_function & is_exported ---

    #[test]
    fn test_is_entry_point_main() {
        assert!(is_plain_entry_point(&sym("main", "main.rs")));
    }

    #[test]
    fn test_is_entry_point_other() {
        assert!(!is_plain_entry_point(&sym("run", "lib.rs")));
    }

    #[test]
    fn test_is_test_function_go_convention() {
        assert!(is_test_function(&sym("TestHandler", "handler.go")));
        assert!(is_test_function(&sym("BenchmarkFast", "bench.go")));
        assert!(is_test_function(&sym("ExampleUsage", "example.go")));
    }

    #[test]
    fn test_is_test_function_python_convention() {
        assert!(is_test_function(&sym("test_validate", "test_auth.py")));
    }

    #[test]
    fn test_is_test_function_test_path() {
        assert!(is_test_function(&sym("helper", "src/tests/helper.rs")));
        assert!(is_test_function(&sym("helper", "src/test/helper.rs")));
    }

    #[test]
    fn test_is_test_function_regular_name() {
        assert!(!is_test_function(&sym("handle_request", "lib.rs")));
    }

    #[test]
    fn test_declared_public_keywords() {
        let contents = HashMap::from([
            (
                "a.ts".to_owned(),
                "export function f() {}\nfunction g() {}".to_owned(),
            ),
            (
                "a.rs".to_owned(),
                "pub fn f() {}\npub(crate) fn g() {}".to_owned(),
            ),
        ]);
        let at = |path: &str, line: usize| TsSymbol {
            start_line: line,
            ..sym("f", path)
        };
        assert!(declared_public(&at("a.ts", 1), &contents));
        assert!(!declared_public(&at("a.ts", 2), &contents));
        assert!(declared_public(&at("a.rs", 1), &contents));
        assert!(!declared_public(&at("a.rs", 2), &contents));
    }

    #[test]
    fn test_has_test_attribute() {
        let contents = HashMap::from([(
            "a.rs".to_owned(),
            "#[test]\nfn checks() {}\n\nfn plain() {}\n#[tokio::test]\nasync fn t() {}".to_owned(),
        )]);
        let at = |line: usize| TsSymbol {
            start_line: line,
            ..sym("f", "a.rs")
        };
        assert!(has_test_attribute(&at(2), &contents));
        assert!(!has_test_attribute(&at(4), &contents));
        assert!(has_test_attribute(&at(6), &contents));
    }

    #[test]
    fn test_is_test_function_js_conventions() {
        assert!(is_test_function(&sym("helper", "src/a.test.ts")));
        assert!(is_test_function(&sym("helper", "src/a.spec.tsx")));
    }

    #[test]
    fn test_is_exported_uppercase() {
        assert!(is_exported(&sym("ParseConfig", "lib.rs")));
    }

    #[test]
    fn test_is_exported_lowercase() {
        assert!(!is_exported(&sym("parse_config", "lib.rs")));
    }

    #[test]
    fn test_to_rg_type_rust() {
        assert_eq!(to_rg_type("rs"), "rust");
    }

    #[test]
    fn test_to_rg_type_python() {
        assert_eq!(to_rg_type("py"), "py");
    }

    #[test]
    fn test_to_rg_type_typescript() {
        assert_eq!(to_rg_type("ts"), "ts");
        assert_eq!(to_rg_type("tsx"), "ts");
    }

    #[test]
    fn test_to_rg_type_javascript() {
        assert_eq!(to_rg_type("js"), "js");
        assert_eq!(to_rg_type("jsx"), "js");
    }

    #[test]
    fn test_to_rg_type_bash() {
        assert_eq!(to_rg_type("sh"), "sh");
        assert_eq!(to_rg_type("bash"), "sh");
    }

    #[test]
    fn test_to_rg_type_unknown() {
        assert_eq!(to_rg_type("go"), "go");
    }

    // --- is_dead_candidate consumes graph.fan_in ---

    #[test]
    fn test_is_dead_candidate_main_never_dead() {
        let fan_in = fan_in_with(&[("main", 0)]);
        assert!(!is_dead_candidate(
            &sym("main", "main.rs"),
            false,
            &fan_in,
            &empty_entries()
        ));
    }

    #[test]
    fn test_is_dead_candidate_with_zero_fan_in_is_dead() {
        let fan_in = HashMap::new();
        assert!(is_dead_candidate(
            &sym("unused", "lib.rs"),
            true, // include_exported so the uppercase guard doesn't kick in
            &fan_in,
            &empty_entries()
        ));
    }

    #[test]
    fn test_is_dead_candidate_with_nonzero_fan_in_not_dead() {
        let fan_in = fan_in_with(&[("used", 3)]);
        assert!(!is_dead_candidate(
            &sym("used", "lib.rs"),
            true,
            &fan_in,
            &empty_entries()
        ));
    }

    #[test]
    fn test_is_dead_candidate_test_fn_not_dead() {
        let fan_in = HashMap::new();
        assert!(!is_dead_candidate(
            &sym("TestHandler", "handler.go"),
            true,
            &fan_in,
            &empty_entries()
        ));
    }

    #[test]
    fn test_is_dead_candidate_exported_excluded_by_default() {
        let fan_in = HashMap::new();
        assert!(!is_dead_candidate(
            &sym("ParseConfig", "lib.rs"),
            false,
            &fan_in,
            &empty_entries()
        ));
    }

    #[test]
    fn test_is_dead_candidate_exported_included_when_flag_set() {
        let fan_in = HashMap::new();
        assert!(is_dead_candidate(
            &sym("ParseConfig", "lib.rs"),
            true,
            &fan_in,
            &empty_entries()
        ));
    }

    // --- EntryPatterns & framework awareness ---

    #[test]
    fn test_framework_patterns_recognise_handler_prefix() {
        let entries = compile_entry_regexes(&[], &None, true).unwrap();
        assert!(entries.is_match("handle_user"));
        assert!(entries.is_match("handler_user"));
    }

    #[test]
    fn test_framework_patterns_disabled_via_flag() {
        let entries = compile_entry_regexes(&[], &None, false).unwrap();
        assert!(!entries.is_match("handle_user"));
        assert!(!entries.is_match("handler_user"));
    }

    #[test]
    fn test_user_entry_regex_blocks_deadcode_classification() {
        let re = vec!["^my_dispatch_\\w+$".to_owned()];
        let entries = compile_entry_regexes(&re, &None, false).unwrap();
        let fan_in = HashMap::new();
        assert!(!is_dead_candidate(
            &sym("my_dispatch_user", "lib.rs"),
            true,
            &fan_in,
            &entries
        ));
        // Non-matching similar name is still dead.
        assert!(is_dead_candidate(
            &sym("my_other_dispatch", "lib.rs"),
            true,
            &fan_in,
            &entries
        ));
    }

    #[test]
    fn test_entry_file_blocks_deadcode_for_listed_patterns() {
        let tmp = std::env::temp_dir().join(format!(
            "skylark-deadcode-entryfile-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() % 1_000_000)
                .unwrap_or(0),
        ));
        std::fs::write(
            &tmp,
            "# comment line\n^auth_handler_\\w+$\n\n^plain_main$\n",
        )
        .unwrap();
        let entries = compile_entry_regexes(&[], &Some(tmp.clone()), false).unwrap();
        let fan_in = HashMap::new();
        assert!(!is_dead_candidate(
            &sym("auth_handler_login", "lib.rs"),
            true,
            &fan_in,
            &entries
        ));
        assert!(!is_dead_candidate(
            &sym("plain_main", "lib.rs"),
            true,
            &fan_in,
            &entries
        ));
        assert!(is_dead_candidate(
            &sym("random_helper", "lib.rs"),
            true,
            &fan_in,
            &entries
        ));
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn test_compile_entry_regex_rejects_invalid_regex() {
        let re = vec!["(unbalanced".to_owned()];
        let err = compile_entry_regexes(&re, &None, false).unwrap_err();
        assert!(err.contains("invalid entry-regex"));
    }

    #[test]
    fn test_compile_entry_file_rejects_missing_path() {
        let res = compile_entry_regexes(
            &[],
            &Some(std::path::PathBuf::from("/nonexistent/xyz")),
            false,
        );
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("cannot read --entry-file"));
    }
}
