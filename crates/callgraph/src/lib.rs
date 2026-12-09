use regex::Regex;
use serde_json::json;
use skylark_core::{emit, rg, utils::*};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    pub path: Option<PathBuf>,
    #[arg(long = "type")]
    pub file_type: Option<String>,
    /// Fan-out threshold for god-function detection
    #[arg(long, default_value = "5")]
    pub god_threshold: usize,
    #[arg(long, default_value = "200")]
    pub limit: usize,
}

#[derive(Clone, Debug)]
pub struct FuncInfo {
    pub file: String,
    pub name: String,
    pub start_line: usize,
    pub end_line: usize,
}

/// A directed call edge: `from` function in `from_file` calls `to` function in `to_file`.
#[derive(Debug, Clone)]
pub struct CallEdge {
    pub from_file: String,
    pub from_function: String,
    pub to_file: String,
    pub to_function: String,
}

/// Built call graph: per-function metrics + edges.
/// Exposed so downstream consumers (`deadcode`) can reuse the work instead of
/// re-running their own call-site detection.
pub struct CallGraph {
    pub funcs: Vec<FuncInfo>,
    /// fan_in[function_name] = number of distinct call sites into this function
    pub fan_in: HashMap<String, usize>,
    /// fan_out[(file, function)] = set of called function names
    pub fan_out: HashMap<(String, String), HashSet<String>>,
    pub edges: Vec<CallEdge>,
}

/// Build the call graph for a directory tree. Public entry point for downstream
/// consumers (e.g. `skylark deadcode`). Use `--type EXT` via `file_type` to scope.
pub fn build_graph(target: &Path, file_type: Option<&str>) -> anyhow::Result<CallGraph> {
    let pats = Patterns::new();
    let files = rg::files(target, file_type, &[])?;
    let (all_funcs, content_cache) = collect_all_functions(&files, &pats);
    let known_names: HashSet<String> = all_funcs.iter().map(|f| f.name.clone()).collect();
    let (fan_out, fan_in) = build_fan_metrics(&all_funcs, &content_cache, &known_names);
    let edges = build_edge_list(&all_funcs, &fan_out);
    Ok(CallGraph {
        funcs: all_funcs,
        fan_in,
        fan_out,
        edges,
    })
}

struct Patterns {
    rust: Regex,
    go: Regex,
    python: Regex,
    bash: Regex,
    js_fn: Regex,
    js_arr: Regex,
    /// Class/object method definitions: `connect() {`, `async fetch<T>(a) {`,
    /// `static load(x: T) {`. Without these, callers inside TS/JS class
    /// bodies are invisible to the call graph, which made every callee —
    /// including ones reached via `this.method()` — look dead.
    js_method: Regex,
    /// Property-method shorthand: `connect = async (arg) => {`.
    js_method_arrow: Regex,
    /// Multi-line method signature: parameter list opens on this line
    /// (`connect(` alone); the body's braces are found by the depth scanner.
    js_method_open: Regex,
}

type FanOut = HashMap<(String, String), HashSet<String>>;
type FanIn = HashMap<String, usize>;

impl Patterns {
    fn new() -> Self {
        Self {
            rust: Regex::new(
                r#"^(?:pub(?:\([^)]*\))?\s+)?(?:(?:const|async|unsafe|extern\s+"[^"]*")\s+)*fn\s+(\w+)"#,
            )
                .expect("static rust function-name regex literal"),
            go: Regex::new(r"^func\s+(?:\([^)]*\)\s+)?(\w+)\s*[\[(]")
                .expect("static go function-name regex literal"),
            python: Regex::new(r"^(?:async\s+)?def\s+(\w+)\s*\(")
                .expect("static python function-name regex literal"),
            bash: Regex::new(r"^(?:function\s+(\w+)\s*[({]|(\w+)\s*\(\s*\)\s*\{)")
                .expect("static bash function-name regex literal"),
            js_fn: Regex::new(
                r"^(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s*\*?\s*(\w+)\s*(?:<[^(]*>)?\s*\(",
            )
                .expect("static js function-name regex literal"),
            js_arr: Regex::new(r"^(?:export\s+)?(?:const|let|var)\s+(\w+)\s*=\s*(?:async\s+)?\(?")
                .expect("static js arrow-assignment regex literal"),
            js_method: Regex::new(
                r"^(?:export\s+)?(?:public\s+|private\s+|protected\s+|static\s+|async\s+|get\s+|set\s+|readonly\s+)*([A-Za-z_$][\w$]*)\s*(?:<[^(]*>)?\s*\([^)]*\)\s*(?::\s*[^(){;=]*)?\{",
            )
            .expect("static js method regex literal"),
            js_method_open: Regex::new(
                r"^(?:export\s+)?(?:public\s+|private\s+|protected\s+|static\s+|async\s+|get\s+|set\s+|readonly\s+)*([A-Za-z_$][\w$]*)\s*(?:<[^(]*>)?\s*\($",
            )
            .expect("static js open-paren method regex literal"),
            js_method_arrow: Regex::new(
                r"^([A-Za-z_$][\w$]*)\s*=\s*(?:async\s+)?(?:\([^)]*\)|[\w$]+)\s*=>\s*\{",
            )
            .expect("static js property-arrow regex literal"),
        }
    }

    /// Control-flow keywords that must never be treated as method definitions.
    fn is_js_keyword(name: &str) -> bool {
        matches!(
            name,
            "if" | "for"
                | "while"
                | "switch"
                | "catch"
                | "try"
                | "do"
                | "return"
                | "function"
                | "else"
                | "case"
                | "new"
                | "await"
                | "yield"
                | "typeof"
                | "void"
                | "delete"
                | "export"
                | "import"
                | "default"
                | "super"
                | "with"
        )
    }

    fn match_line(&self, line: &str, lang: &Lang) -> Option<String> {
        let t = line.trim();
        match lang {
            Lang::Rust => self.rust.captures(t).map(|c| c[1].to_owned()),
            Lang::Go => self.go.captures(t).map(|c| c[1].to_owned()),
            Lang::Python => self.python.captures(t).map(|c| c[1].to_owned()),
            Lang::Bash => self
                .bash
                .captures(t)
                .and_then(|c| c.get(1).or_else(|| c.get(2)).map(|m| m.as_str().to_owned())),
            Lang::JsTs => {
                let is_arrow = t.contains("=>");
                self.js_fn
                    .captures(t)
                    .map(|c| c[1].to_owned())
                    .or_else(|| self.js_arr.captures(t).map(|c| c[1].to_owned()))
                    .or_else(|| {
                        if is_arrow {
                            self.js_method_arrow.captures(t).map(|c| c[1].to_owned())
                        } else {
                            None
                        }
                    })
                    .or_else(|| {
                        if !is_arrow {
                            self.js_method
                                .captures(t)
                                .or_else(|| self.js_method_open.captures(t))
                                .map(|c| c[1].to_owned())
                                .filter(|n| !Self::is_js_keyword(n))
                        } else {
                            None
                        }
                    })
            }
        }
    }
}

/// Functions defined in `content`, detected by per-language signature regexes.
pub fn file_functions(content: &str, path: &str, lang: &Lang) -> Vec<FuncInfo> {
    static PATS: std::sync::OnceLock<Patterns> = std::sync::OnceLock::new();
    extract_functions(content, path, lang, PATS.get_or_init(Patterns::new))
}

fn extract_functions(content: &str, path: &str, lang: &Lang, pats: &Patterns) -> Vec<FuncInfo> {
    let lines: Vec<&str> = content.lines().collect();
    let mut funcs = Vec::new();

    for (i, line) in lines.iter().enumerate() {
        if let Some(name) = pats.match_line(line, lang) {
            if name.is_empty() {
                continue;
            }
            let end_line = match lang {
                Lang::Python => find_end_indent(&lines, i),
                _ => find_end_brace(&lines, i),
            };
            funcs.push(FuncInfo {
                file: path.to_owned(),
                name,
                start_line: i + 1,
                end_line,
            });
        }
    }

    funcs
}

/// Single-pass O(n) call detection: scan body for `identifier(` patterns.
fn find_calls(body: &str, known: &HashSet<String>) -> HashSet<String> {
    let mut calls = HashSet::new();
    let bytes = body.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &body[start..i];
            if known.contains(ident) && body[i..].trim_start().starts_with('(') {
                calls.insert(ident.to_owned());
            }
        } else {
            i += 1;
        }
    }
    calls
}

/// Names in `known` that appear as bare identifiers (not followed by `(`, e.g.
/// `Value: newFailer`) outside comments and outside the `defs` lines.
pub fn find_value_refs(
    defs: &[FuncInfo],
    content_cache: &HashMap<String, String>,
    known: &HashSet<String>,
) -> HashSet<String> {
    let defs: HashSet<(&str, usize, &str)> = defs
        .iter()
        .map(|f| (f.file.as_str(), f.start_line, f.name.as_str()))
        .collect();
    let mut refs = HashSet::new();
    for (file, content) in content_cache {
        let hash_comments = matches!(
            Lang::detect(Path::new(file)),
            Some(Lang::Python) | Some(Lang::Bash)
        );
        let mut in_block = false;
        for (idx, raw) in content.lines().enumerate() {
            let line = strip_comments(raw, hash_comments, &mut in_block);
            let bytes = line.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
                    i += 1;
                    continue;
                }
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let ident = &line[start..i];
                if known.contains(ident)
                    && !line[i..].trim_start().starts_with('(')
                    && !defs.contains(&(file.as_str(), idx + 1, ident))
                {
                    refs.insert(ident.to_owned());
                }
            }
        }
    }
    refs
}

/// Drop `//` or `#` line comments and `/* */` block comments (C-like only).
fn strip_comments(line: &str, hash_comments: bool, in_block: &mut bool) -> String {
    if hash_comments {
        return line.split('#').next().unwrap_or("").to_owned();
    }
    let mut out = String::new();
    let mut rest = line;
    loop {
        if *in_block {
            match rest.find("*/") {
                Some(end) => {
                    *in_block = false;
                    rest = &rest[end + 2..];
                }
                None => return out,
            }
        }
        let line_c = rest.find("//");
        let block_c = rest.find("/*");
        match (line_c, block_c) {
            (Some(l), Some(b)) if b < l => {
                out.push_str(&rest[..b]);
                *in_block = true;
                rest = &rest[b + 2..];
            }
            (None, Some(b)) => {
                out.push_str(&rest[..b]);
                *in_block = true;
                rest = &rest[b + 2..];
            }
            (Some(l), _) => {
                out.push_str(&rest[..l]);
                return out;
            }
            (None, None) => {
                out.push_str(rest);
                return out;
            }
        }
    }
}

fn collect_all_functions(
    files: &[PathBuf],
    pats: &Patterns,
) -> (Vec<FuncInfo>, HashMap<String, String>) {
    let mut all_funcs: Vec<FuncInfo> = Vec::new();
    let mut content_cache: HashMap<String, String> = HashMap::new();

    for f in files {
        if let Some(lang) = Lang::detect(f) {
            let path_str = f.to_string_lossy().into_owned();
            if let Ok(content) = fs::read_to_string(f) {
                let mut funcs = extract_functions(&content, &path_str, &lang, pats);
                all_funcs.append(&mut funcs);
                content_cache.insert(path_str, content);
            }
        }
    }

    (all_funcs, content_cache)
}

fn build_fan_metrics(
    all_funcs: &[FuncInfo],
    content_cache: &HashMap<String, String>,
    known_names: &HashSet<String>,
) -> (FanOut, FanIn) {
    let mut fan_out: FanOut = HashMap::new();
    let mut fan_in: FanIn = HashMap::new();

    let mut funcs_by_file: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, f) in all_funcs.iter().enumerate() {
        funcs_by_file.entry(f.file.clone()).or_default().push(idx);
    }

    for (file, indices) in &funcs_by_file {
        let Some(content) = content_cache.get(file) else {
            continue;
        };
        let lines: Vec<&str> = content.lines().collect();

        for &idx in indices {
            let func = &all_funcs[idx];
            let s = (func.start_line - 1).min(lines.len());
            let e = func.end_line.min(lines.len());
            let body = lines[s..e].join("\n");

            let mut calls = find_calls(&body, known_names);
            calls.remove(&func.name);

            for called in &calls {
                *fan_in.entry(called.clone()).or_insert(0) += 1;
            }
            fan_out.insert((func.file.clone(), func.name.clone()), calls);
        }
    }

    (fan_out, fan_in)
}

fn emit_nodes(
    sorted: &[FuncInfo],
    fan_out: &FanOut,
    fan_in: &FanIn,
    god_threshold: usize,
    limit: usize,
) -> usize {
    let mut count = 0;
    for func in sorted.iter().take(limit) {
        let fo = fan_out
            .get(&(func.file.clone(), func.name.clone()))
            .map(|s| s.len())
            .unwrap_or(0);
        let fi = fan_in.get(&func.name).copied().unwrap_or(0);
        emit::emit(
            "callgraph.node",
            json!({
                "file":            func.file,
                "function":        func.name,
                "start_line":      func.start_line,
                "fan_in":          fi,
                "fan_out":         fo,
                "is_god_function": fo > god_threshold,
            }),
        );
        count += 1;
    }
    count
}

/// Construct the canonical edge list from fan-out, sorted by (from_file, from_function, to_function).
/// Public via `build_graph().edges` so downstream consumers see the same edges `callgraph` emits.
fn build_edge_list(all_funcs: &[FuncInfo], fan_out: &FanOut) -> Vec<CallEdge> {
    let mut edges: Vec<CallEdge> = Vec::new();
    for func in all_funcs {
        let key = (func.file.clone(), func.name.clone());
        let Some(calls) = fan_out.get(&key) else {
            continue;
        };
        if calls.is_empty() {
            continue;
        }
        let mut sorted_calls: Vec<&String> = calls.iter().collect();
        sorted_calls.sort();
        for called_name in sorted_calls {
            if let Some(target) = all_funcs.iter().find(|f| &f.name == called_name) {
                edges.push(CallEdge {
                    from_file: func.file.clone(),
                    from_function: func.name.clone(),
                    to_file: target.file.clone(),
                    to_function: called_name.clone(),
                });
            }
        }
    }
    edges
}

fn emit_edges(edges: &[CallEdge], limit: usize) -> usize {
    let mut count = 0;
    for edge in edges.iter().take(limit) {
        emit::emit(
            "callgraph.edge",
            json!({
                "from_file":     edge.from_file,
                "from_function": edge.from_function,
                "to_file":       edge.to_file,
                "to_function":   edge.to_function,
            }),
        );
        count += 1;
    }
    count
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));

    let graph = build_graph(&target, args.file_type.as_deref())?;
    if graph.funcs.is_empty() {
        emit::meta(0, false, start);
        return Ok(());
    }

    let mut sorted = graph.funcs.clone();
    sorted.sort_by(|a, b| (&a.file, &a.name).cmp(&(&b.file, &b.name)));
    let truncated = sorted.len() > args.limit;

    let nodes = emit_nodes(
        &sorted,
        &graph.fan_out,
        &graph.fan_in,
        args.god_threshold,
        args.limit,
    );
    let edges = emit_edges(&graph.edges, args.limit);

    emit::meta(nodes + edges, truncated, start);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pats() -> Patterns {
        Patterns::new()
    }

    #[test]
    fn test_ts_class_methods_are_function_definitions() {
        let pats = pats();
        let src = r#"import { Client } from "./client";

export class Store {
  constructor(client: Client) {
    this.client = client;
  }

  async connect(user: string) {
    this.client.send(user);
  }

  private helper(x: number): number {
    return x + 1;
  }

  static load(data: string) {
    return data.trim();
  }
}
"#;
        let funcs = extract_functions(src, "store.ts", &Lang::JsTs, &pats);
        let names: Vec<&str> = funcs.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"constructor"), "names: {names:?}");
        assert!(names.contains(&"connect"), "names: {names:?}");
        assert!(names.contains(&"helper"), "names: {names:?}");
        assert!(names.contains(&"load"), "names: {names:?}");
    }

    #[test]
    fn test_this_method_calls_count_as_fan_out() {
        // this.send() inside connect() must register `send` — previously every
        // callee reached via this.method() showed fan_out 0.
        let pats = pats();
        let src = r#"class Store {
  connect(user: string) {
    this.send(user);
  }
  send(user: string) {
    log(user);
  }
}
"#;
        let funcs = extract_functions(src, "a.ts", &Lang::JsTs, &pats);
        assert!(funcs.iter().any(|f| f.name == "send"));
        assert!(funcs.iter().any(|f| f.name == "connect"));

        let cache: HashMap<String, String> =
            [("a.ts".to_owned(), src.to_owned())].into_iter().collect();
        let known: HashSet<String> = funcs.iter().map(|f| f.name.clone()).collect();
        let (fan_out, fan_in) = build_fan_metrics(&funcs, &cache, &known);
        assert!(
            fan_in.get("send").copied().unwrap_or(0) >= 1,
            "this.send() should count as a call site: {fan_in:?}"
        );
        let calls = fan_out
            .get(&("a.ts".to_owned(), "connect".to_owned()))
            .expect("connect fan_out entry");
        assert!(calls.contains("send"), "fan_out(connect)={calls:?}");
    }

    #[test]
    fn test_cross_file_calls_resolve_to_imported_definition() {
        // exported top-level fn called via `mod`-qualified/member syntax in
        // another module must count as a caller for the exporting file.
        let pats = pats();
        let helper = "export function validateUser(u: string) {\n  return u.trim();\n}\n";
        let caller = "import { validateUser } from \"./helper\";\n\nfunction run(): void {\n  validateUser(\"ben\");\n  console.log(\"ok\");\n}\n";
        let funcs = [
            extract_functions(helper, "helper.ts", &Lang::JsTs, &pats),
            extract_functions(caller, "main.ts", &Lang::JsTs, &pats),
        ]
        .concat();

        let mut cache: HashMap<String, String> = HashMap::new();
        cache.insert("helper.ts".to_owned(), helper.to_owned());
        cache.insert("main.ts".to_owned(), caller.to_owned());
        let known: HashSet<String> = funcs.iter().map(|f| f.name.clone()).collect();
        let (fan_out, fan_in) = build_fan_metrics(&funcs, &cache, &known);

        assert!(
            fan_in.get("validateUser").copied().unwrap_or(0) >= 1,
            "import-called export should gain fan_in: {fan_in:?}"
        );
        let calls = fan_out
            .get(&("main.ts".to_owned(), "run".to_owned()))
            .expect("run fan_out entry");
        assert!(calls.contains("validateUser"), "fan_out(run)={calls:?}");
    }

    #[test]
    fn test_control_flow_keywords_are_not_methods() {
        let pats = pats();
        let src = "function run(): void {\n  if (cond) {\n    while (more) {\n      switch (x) {\n      }\n    }\n  }\n}\n";
        let funcs = extract_functions(src, "a.ts", &Lang::JsTs, &pats);
        let names: Vec<&str> = funcs.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["run"], "only real functions, not keywords");
    }

    #[test]
    fn test_property_arrow_method_extracted() {
        let pats = pats();
        let src =
            "class Store {\n  connect = async (user: string) => {\n    this.send(user);\n  };\n}\n";
        let funcs = extract_functions(src, "a.ts", &Lang::JsTs, &pats);
        assert!(
            funcs.iter().any(|f| f.name == "connect"),
            "property-arrow method should be extracted: {:?}",
            funcs
        );
    }

    #[test]
    fn test_generic_definitions_extracted() {
        let pats = pats();
        let go = "func PrintObjects[T runtime.Object](objs []T) {\n\tnewTable(objs)\n}\n\nfunc newTable(x any) {\n}\n";
        let funcs = extract_functions(go, "a.go", &Lang::Go, &pats);
        let names: Vec<&str> = funcs.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["PrintObjects", "newTable"]);

        let ts = "export function pick<T>(xs: T[]): T {\n  return xs[0];\n}\n";
        let funcs = extract_functions(ts, "a.ts", &Lang::JsTs, &pats);
        assert!(funcs.iter().any(|f| f.name == "pick"), "{funcs:?}");

        let rs = "pub(crate) const unsafe fn raw() {}\n";
        let funcs = extract_functions(rs, "a.rs", &Lang::Rust, &pats);
        assert!(funcs.iter().any(|f| f.name == "raw"), "{funcs:?}");
    }

    #[test]
    fn test_value_refs_skip_comments_and_definitions() {
        let pats = pats();
        let src = "// newFailer builds a failer.\nfunc newFailer() {\n}\n\nfunc init() {\n\tregister(Reg{Value: newFailer})\n}\n\n// unused is documented only.\nfunc unused() {\n}\n\nfunc register(r any) {\n}\n";
        let funcs = extract_functions(src, "a.go", &Lang::Go, &pats);
        let known: HashSet<String> = funcs.iter().map(|f| f.name.clone()).collect();
        let cache = HashMap::from([("a.go".to_owned(), src.to_owned())]);
        let refs = find_value_refs(&funcs, &cache, &known);
        assert!(refs.contains("newFailer"), "{refs:?}");
        assert!(!refs.contains("unused"), "{refs:?}");
    }

    #[test]
    fn test_strip_comments_block_spans_lines() {
        let mut in_block = false;
        assert_eq!(strip_comments("a /* b", false, &mut in_block), "a ");
        assert!(in_block);
        assert_eq!(strip_comments("c */ d // e", false, &mut in_block), " d ");
        assert!(!in_block);
        assert_eq!(strip_comments("x # y", true, &mut in_block), "x ");
    }
}
