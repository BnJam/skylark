use serde_json::{json, Value};
use skylark_core::{emit, rg};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Directory or file to scope the analysis
    pub path: Option<PathBuf>,
    /// Restrict to one language (go, py, ts, js, tsx, rust, java, ruby, sh)
    #[arg(long = "type")]
    pub file_type: Option<String>,
    #[arg(long, default_value = "1000")]
    pub limit: usize,
    /// Include files normally excluded by ignore rules (.gitignore, build output dirs)
    #[arg(long)]
    pub no_ignore: bool,
}

struct ImportRecord {
    path: String,
    module: String,
    symbols: Vec<String>,
    kind: &'static str,
    lang: &'static str,
    package: Option<String>,
}

/// Returns `(importer_path, imported_module)` pairs for use by other crates (e.g. rank).
pub fn import_edges(target: &Path, file_type: Option<&str>) -> Vec<(String, String)> {
    import_edges_scoped(target, file_type, &[])
        .into_iter()
        .map(|(path, module, _)| (path, module))
        .collect()
}

/// `(importer_path, imported_module, lang)` with explicit rg extra args (e.g. `--no-ignore`).
/// Go importers are package dirs; other languages are files.
pub fn import_edges_scoped(
    target: &Path,
    file_type: Option<&str>,
    extra_args: &[&str],
) -> Vec<(String, String, &'static str)> {
    collect_all(target, file_type, extra_args)
        .into_iter()
        .map(|r| (r.path, r.module, r.lang))
        .collect()
}

fn collect_all(target: &Path, ft: Option<&str>, extra_args: &[&str]) -> Vec<ImportRecord> {
    let mut records: Vec<ImportRecord> = Vec::new();

    if ft.is_none() || ft == Some("go") {
        records.extend(collect_go(target, extra_args));
    }
    if ft.is_none() || matches!(ft, Some("py") | Some("python")) {
        records.extend(collect_python(target, extra_args));
    }
    if ft.is_none() || matches!(ft, Some("rust") | Some("rs")) {
        records.extend(collect_rust(target, extra_args));
    }
    // rg's `ts` type covers `.tsx`; the `tsx` pass runs only when asked for.
    for (lang, rg_type) in [("typescript", "ts"), ("javascript", "js"), ("tsx", "tsx")] {
        if (ft.is_none() && rg_type != "tsx") || ft == Some(rg_type) || ft == Some(lang) {
            records.extend(collect_js_ts(target, lang, rg_type, extra_args));
        }
    }
    if ft.is_none() || matches!(ft, Some("java")) {
        records.extend(collect_simple(
            target,
            "java",
            "java",
            "import",
            r"^\s*import\s+(?:static\s+)?[\w.]+",
            extract_java,
            extra_args,
        ));
    }
    if ft.is_none() || matches!(ft, Some("ruby") | Some("rb")) {
        records.extend(collect_simple(
            target,
            "ruby",
            "ruby",
            "import",
            r#"^\s*require(?:_relative)?\s+['"][^'"]+['"]"#,
            extract_quoted,
            extra_args,
        ));
    }
    if ft.is_none() || matches!(ft, Some("sh") | Some("bash")) {
        records.extend(collect_simple(
            target,
            "bash",
            "sh",
            "import",
            r"^\.\s+\S+|^source\s+\S+",
            extract_bash,
            extra_args,
        ));
    }

    records
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = std::time::Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));
    let ft = args.file_type.as_deref();

    if !target.exists() {
        emit::error(&format!("path not found: {}", target.display()));
        std::process::exit(1);
    }

    let extra: &[&str] = if args.no_ignore {
        &["--no-ignore"]
    } else {
        &[]
    };
    let mut records = collect_all(&target, ft, extra);

    records.sort_by(|a, b| (&a.path, &a.module).cmp(&(&b.path, &b.module)));

    let truncated = records.len() > args.limit;
    let count = records.len().min(args.limit);

    for rec in records.iter().take(args.limit) {
        let mut data = json!({
            "path":    rec.path,
            "module":  rec.module,
            "symbols": rec.symbols,
            "kind":    rec.kind,
            "lang":    rec.lang,
        });
        if let Some(pkg) = &rec.package {
            data["package"] = Value::String(pkg.clone());
        }
        emit::emit("imports.statement", data);
    }

    emit::meta(count, truncated, start);
    Ok(())
}

// ---------------------------------------------------------------------------
// Go — package-level
// ---------------------------------------------------------------------------

fn collect_go(target: &Path, extra_args: &[&str]) -> Vec<ImportRecord> {
    // Map directory → package name (from `package X` declaration).
    let mut dir_pkg: HashMap<String, String> = HashMap::new();
    if let Ok(matches) = rg::search_json(
        target,
        r"^\bpackage\b\s+([a-zA-Z_]\w*)",
        true,
        Some("go"),
        extra_args,
    ) {
        for m in matches {
            let dir = parent_dir(&m.path);
            if let std::collections::hash_map::Entry::Vacant(entry) = dir_pkg.entry(dir) {
                if let Some(name) = m.text.split_whitespace().nth(1) {
                    entry.insert(name.to_owned());
                }
            }
        }
    }

    // Map directory → set of (module, alias) pairs, deduped across files.
    let mut dir_imports: HashMap<String, HashSet<(String, Option<String>)>> = HashMap::new();

    // Lines inside grouped import blocks: optional alias then quoted path,
    // nothing after but a comment (rejects `"key": v,` and `"s",` literals).
    if let Ok(matches) = rg::search_json(
        target,
        r#"^\s*(?:[a-zA-Z_.]\w*\s+)?"([a-zA-Z][a-zA-Z0-9./\-_]+)"\s*(?://.*)?$"#,
        true,
        Some("go"),
        extra_args,
    ) {
        for m in matches {
            if let Some((module, alias)) = parse_go_import_line(&m.text) {
                dir_imports
                    .entry(parent_dir(&m.path))
                    .or_default()
                    .insert((module, alias));
            }
        }
    }

    // Single-line form: `import "path"` or `import alias "path"`.
    if let Ok(matches) = rg::search_json(
        target,
        r#"^\s*import\s+(?:[a-zA-Z_.]\w*\s+)?"([a-zA-Z][a-zA-Z0-9./\-_]+)""#,
        true,
        Some("go"),
        extra_args,
    ) {
        for m in matches {
            if let Some((module, alias)) = parse_go_single_import(&m.text) {
                dir_imports
                    .entry(parent_dir(&m.path))
                    .or_default()
                    .insert((module, alias));
            }
        }
    }

    let mut records = Vec::new();
    let mut dirs: Vec<_> = dir_imports.keys().cloned().collect();
    dirs.sort();
    for dir in dirs {
        let pkg_name = dir_pkg.get(&dir).cloned();
        let mut imports: Vec<_> = dir_imports
            .remove(&dir)
            .expect("dir was sourced from dir_imports.keys()")
            .into_iter()
            .collect();
        imports.sort_by(|a, b| a.0.cmp(&b.0));
        for (module, alias) in imports {
            let symbols: Vec<String> = alias.map(|a| vec![a]).unwrap_or_default();
            records.push(ImportRecord {
                path: dir.clone(),
                module,
                symbols,
                kind: "import",
                lang: "go",
                package: pkg_name.clone(),
            });
        }
    }
    records
}

fn parse_go_import_line(text: &str) -> Option<(String, Option<String>)> {
    let t = text.trim();
    // `_ "module"`, `. "module"`, `alias "module"`, or just `"module"`
    let q = t.find('"')?;
    let after = &t[q + 1..];
    let end = after.find('"')?;
    let module = after[..end].to_owned();
    if module.is_empty() {
        return None;
    }
    // Alias is the token before the quote (if any), excluding blank/dot imports.
    let prefix = t[..q].trim();
    if prefix == "return" {
        return None;
    }
    let alias = if prefix.is_empty() || prefix == "_" || prefix == "." {
        None
    } else {
        Some(prefix.to_owned())
    };
    Some((module, alias))
}

fn parse_go_single_import(text: &str) -> Option<(String, Option<String>)> {
    // `import "module"` or `import alias "module"`
    let t = text.trim().strip_prefix("import")?.trim();
    parse_go_import_line(t)
}

// ---------------------------------------------------------------------------
// Python — file-level, with symbol extraction for `from X import a, b`
// ---------------------------------------------------------------------------

fn collect_python(target: &Path, extra_args: &[&str]) -> Vec<ImportRecord> {
    let mut records = Vec::new();

    // `from X import a, b, c` — captures module and symbol list
    if let Ok(matches) = rg::search_json(
        target,
        r"^from\s+[\w.]+\s+import\s+\S",
        true,
        Some("py"),
        extra_args,
    ) {
        for m in matches {
            if let Some((module, symbols)) = parse_python_from(&m.text) {
                records.push(ImportRecord {
                    path: m.path.to_string_lossy().into_owned(),
                    module,
                    symbols,
                    kind: "import",
                    lang: "python",
                    package: None,
                });
            }
        }
    }

    // `import foo.bar` or `import foo.bar as fb`
    if let Ok(matches) = rg::search_json(target, r"^import\s+[\w.]+", true, Some("py"), extra_args)
    {
        for m in matches {
            if let Some(module) = parse_python_import(&m.text) {
                records.push(ImportRecord {
                    path: m.path.to_string_lossy().into_owned(),
                    module,
                    symbols: vec![],
                    kind: "import",
                    lang: "python",
                    package: None,
                });
            }
        }
    }

    records
}

fn parse_python_from(text: &str) -> Option<(String, Vec<String>)> {
    let t = text.trim().strip_prefix("from")?.trim();
    let idx = t.find(" import ")?;
    let module = t[..idx].trim().to_owned();
    let rest = t[idx + 8..].trim();
    // Strip parentheses for multi-line imports captured as a single line
    let rest = rest.trim_matches(|c| c == '(' || c == ')');
    let symbols: Vec<String> = rest
        .split(',')
        .map(|s| s.split_whitespace().next().unwrap_or("").to_owned())
        .filter(|s| !s.is_empty() && s != "*")
        .collect();
    Some((module, symbols))
}

fn parse_python_import(text: &str) -> Option<String> {
    let t = text.trim().strip_prefix("import")?.trim();
    // Take the first module name (before ` as` or `,`)
    let module = t.split([',', ' ']).next()?.trim();
    if module.is_empty() {
        None
    } else {
        Some(module.to_owned())
    }
}

// ---------------------------------------------------------------------------
// Rust — file-level, `use` statements
// ---------------------------------------------------------------------------

fn collect_rust(target: &Path, extra_args: &[&str]) -> Vec<ImportRecord> {
    let mut records = Vec::new();
    if let Ok(matches) = rg::search_json(
        target,
        r"^\s*(?:pub\s+)?use\s+[\w:]",
        true,
        Some("rust"),
        extra_args,
    ) {
        for m in matches {
            if let Some(module) = extract_rust_use(&m.text) {
                records.push(ImportRecord {
                    path: m.path.to_string_lossy().into_owned(),
                    module,
                    symbols: vec![],
                    kind: "use",
                    lang: "rust",
                    package: None,
                });
            }
        }
    }
    records
}

fn extract_rust_use(text: &str) -> Option<String> {
    let t = text.trim();
    let t = if let Some(r) = t.strip_prefix("pub ") {
        r.trim()
    } else {
        t
    };
    let t = t.strip_prefix("use ")?.trim().trim_end_matches(';');
    let segs: Vec<&str> = t.split("::").take(2).collect();
    let joined = segs.join("::");
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

// ---------------------------------------------------------------------------
// JS / TS / TSX — file-level, ESM + CommonJS
// ---------------------------------------------------------------------------

fn collect_js_ts(
    target: &Path,
    lang: &'static str,
    rg_type: &'static str,
    extra_args: &[&str],
) -> Vec<ImportRecord> {
    let mut records = Vec::new();

    // Named ESM imports: `import { A, B } from 'module'`
    if let Ok(matches) = rg::search_json(
        target,
        r#"import\s*\{[^}]+\}\s*from\s*['"][^'"]+['"]"#,
        true,
        Some(rg_type),
        extra_args,
    ) {
        for m in matches {
            if let Some((module, symbols)) = parse_esm_named(&m.text) {
                records.push(ImportRecord {
                    path: m.path.to_string_lossy().into_owned(),
                    module,
                    symbols,
                    kind: "import",
                    lang,
                    package: None,
                });
            }
        }
    }

    // Default / namespace / side-effect ESM: `import X from '...'`, `import * as X from '...'`, `import '...'`
    if let Ok(matches) = rg::search_json(
        target,
        r#"(?:^|[^a-zA-Z])import\s+(?:\w+|\*\s+as\s+\w+|['"])[^{]"#,
        true,
        Some(rg_type),
        extra_args,
    ) {
        for m in matches {
            if let Some(module) = extract_quoted(&m.text) {
                // Skip if we already covered this line via the named-import pass
                if !m.text.contains('{') {
                    records.push(ImportRecord {
                        path: m.path.to_string_lossy().into_owned(),
                        module,
                        symbols: vec![],
                        kind: "import",
                        lang,
                        package: None,
                    });
                }
            }
        }
    }

    // CommonJS: `require('...')`
    if let Ok(matches) = rg::search_json(
        target,
        r#"require\s*\(['"][^'"]+['"]\)"#,
        true,
        Some(rg_type),
        extra_args,
    ) {
        for m in matches {
            if let Some(module) = extract_quoted(&m.text) {
                records.push(ImportRecord {
                    path: m.path.to_string_lossy().into_owned(),
                    module,
                    symbols: vec![],
                    kind: "require",
                    lang,
                    package: None,
                });
            }
        }
    }

    records
}

fn parse_esm_named(text: &str) -> Option<(String, Vec<String>)> {
    let brace_start = text.find('{')?;
    let brace_end = text.find('}')?;
    let symbols_raw = &text[brace_start + 1..brace_end];
    let symbols: Vec<String> = symbols_raw
        .split(',')
        .map(|s| {
            // Handle `RealName as Alias` — take the alias (what's actually bound)
            let parts: Vec<&str> = s.split_whitespace().collect();
            match parts.as_slice() {
                [_, "as", alias] => alias.to_string(),
                [name, ..] => name.to_string(),
                [] => String::new(),
            }
        })
        .filter(|s| !s.is_empty())
        .collect();
    let module = extract_quoted(text)?;
    Some((module, symbols))
}

// ---------------------------------------------------------------------------
// Generic collector for simple single-pattern languages
// ---------------------------------------------------------------------------

fn collect_simple(
    target: &Path,
    lang: &'static str,
    rg_type: &'static str,
    kind: &'static str,
    pattern: &str,
    extractor: fn(&str) -> Option<String>,
    extra_args: &[&str],
) -> Vec<ImportRecord> {
    let mut records = Vec::new();
    if let Ok(matches) = rg::search_json(target, pattern, true, Some(rg_type), extra_args) {
        for m in matches {
            if let Some(module) = extractor(&m.text) {
                records.push(ImportRecord {
                    path: m.path.to_string_lossy().into_owned(),
                    module,
                    symbols: vec![],
                    kind,
                    lang,
                    package: None,
                });
            }
        }
    }
    records
}

// ---------------------------------------------------------------------------
// Shared extractors
// ---------------------------------------------------------------------------

fn extract_quoted(text: &str) -> Option<String> {
    let (s, qc) = text.char_indices().find(|(_, c)| *c == '"' || *c == '\'')?;
    let after = &text[s + qc.len_utf8()..];
    let e = after.find(qc)?;
    let tgt = &after[..e];
    if tgt.is_empty() {
        None
    } else {
        Some(tgt.to_owned())
    }
}

fn extract_java(text: &str) -> Option<String> {
    let t = text.trim().strip_prefix("import ")?;
    let t = if let Some(r) = t.strip_prefix("static ") {
        r
    } else {
        t
    };
    let t = t.trim_end_matches(';').trim_end_matches(".*");
    let segs: Vec<&str> = t.split('.').take(3).collect();
    if segs.is_empty() {
        None
    } else {
        Some(segs.join("."))
    }
}

fn extract_bash(text: &str) -> Option<String> {
    let t = text.trim();
    let path = if let Some(r) = t.strip_prefix("source ") {
        r.trim()
    } else {
        let r = t.strip_prefix(". ")?;
        r.trim()
    };
    let path = path
        .trim_matches(|c| c == '\'' || c == '"')
        .trim_end_matches(';');
    let path = strip_var_prefixes(path);
    let path = path.strip_prefix("./").unwrap_or(path);
    if path.is_empty()
        || !path
            .chars()
            .all(|c| c.is_alphanumeric() || "._/-".contains(c))
    {
        None
    } else {
        Some(path.to_owned())
    }
}

fn strip_var_prefixes(mut s: &str) -> &str {
    loop {
        if let Some(r) = s.strip_prefix("${") {
            if let Some(i) = r.find("}/") {
                s = &r[i + 2..];
                continue;
            }
        }
        if let Some(r) = s.strip_prefix("$(") {
            if let Some(i) = r.find(")/") {
                s = &r[i + 2..];
                continue;
            }
        }
        if s.starts_with('$') {
            if let Some(i) = s.find('/') {
                s = &s[i + 1..];
                continue;
            }
        }
        break;
    }
    s
}

// ---------------------------------------------------------------------------
// Utilities
// ---------------------------------------------------------------------------

fn parent_dir(path: &Path) -> String {
    path.parent()
        .map(|p| {
            let s = p.to_string_lossy();
            let s = s.strip_prefix("./").unwrap_or(&s);
            if s.is_empty() {
                ".".to_owned()
            } else {
                s.to_owned()
            }
        })
        .unwrap_or_else(|| ".".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_go_import_line() {
        assert_eq!(
            parse_go_import_line(r#"corev1 "k8s.io/api/core/v1""#),
            Some(("k8s.io/api/core/v1".to_owned(), Some("corev1".to_owned())))
        );
        assert_eq!(
            parse_go_import_line(r#"_ "embed""#),
            Some(("embed".to_owned(), None))
        );
        assert_eq!(parse_go_import_line(r#"return "default""#), None);
    }
}
