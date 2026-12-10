use serde_json::json;
use skylark_core::{emit, rg, utils::*};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;
use tree_sitter::{Node, Parser};

#[derive(Debug, clap::Args)]
pub struct Args {
    pub path: Option<PathBuf>,
    /// Also report locals shadowing outer bindings (overlaps govet shadow)
    #[arg(long)]
    pub locals: bool,
    /// Report `t`/`b`/`f` testing parameters shadowing a same-typed outer binding
    #[arg(long)]
    pub include_testing: bool,
    /// Never report this name (repeatable)
    #[arg(long)]
    pub allow: Vec<String>,
    /// Exclude files matching glob pattern (repeatable)
    #[arg(long)]
    pub exclude: Vec<String>,
    /// Skip files marked generated (`Code generated ... DO NOT EDIT`, `@generated`)
    #[arg(long)]
    pub skip_generated: bool,
    #[arg(long, default_value = "200")]
    pub limit: usize,
}

#[derive(Clone, Copy, Default)]
struct Opts {
    locals: bool,
    include_testing: bool,
}

#[derive(Clone)]
struct Binding {
    line: usize,
    kind: &'static str,
    ty: Option<String>,
}

#[derive(Debug, PartialEq)]
struct Hit {
    line: usize,
    col: usize,
    name: String,
    inner_kind: &'static str,
    inner_type: Option<String>,
    outer_kind: &'static str,
    outer_line: usize,
    outer_type: Option<String>,
    enclosing_fn: String,
}

const TESTING_TYPES: &[&str] = &["*testing.T", "*testing.B", "*testing.F", "testing.TB"];

struct Walker<'a> {
    src: &'a [u8],
    opts: Opts,
    scopes: Vec<HashMap<String, Binding>>,
    func: String,
    hits: Vec<Hit>,
}

impl<'a> Walker<'a> {
    fn text(&self, n: Node) -> String {
        n.utf8_text(self.src).unwrap_or_default().to_owned()
    }

    fn declare(&mut self, id: Node, kind: &'static str, ty: Option<String>, report: bool) {
        let name = self.text(id);
        if name == "_" || name.is_empty() {
            return;
        }
        let Some((current, outer)) = self.scopes.split_last() else {
            return;
        };
        if current.contains_key(&name) {
            return;
        }
        if report {
            if let Some(b) = outer.iter().rev().find_map(|s| s.get(&name)) {
                let testing_pair =
                    ty.as_deref().is_some_and(|t| TESTING_TYPES.contains(&t)) && b.ty == ty;
                if self.opts.include_testing || !testing_pair {
                    self.hits.push(Hit {
                        line: id.start_position().row + 1,
                        col: id.start_position().column + 1,
                        name: name.clone(),
                        inner_kind: kind,
                        inner_type: ty.clone(),
                        outer_kind: b.kind,
                        outer_line: b.line,
                        outer_type: b.ty.clone(),
                        enclosing_fn: self.func.clone(),
                    });
                }
            }
        }
        let line = id.start_position().row + 1;
        if let Some(s) = self.scopes.last_mut() {
            s.insert(name, Binding { line, kind, ty });
        }
    }

    fn declare_params(&mut self, list: Option<Node>, kind: &'static str, report: bool) {
        let Some(list) = list else { return };
        let mut c = list.walk();
        for decl in list.named_children(&mut c) {
            let variadic = decl.kind() == "variadic_parameter_declaration";
            if !variadic && decl.kind() != "parameter_declaration" {
                continue;
            }
            let ty = decl.child_by_field_name("type").map(|t| {
                let t = self.text(t);
                if variadic {
                    format!("...{t}")
                } else {
                    t
                }
            });
            let mut nc = decl.walk();
            let names: Vec<Node> = decl.children_by_field_name("name", &mut nc).collect();
            for id in names {
                self.declare(id, kind, ty.clone(), report);
            }
        }
    }

    fn declare_list(&mut self, list: Option<Node>) {
        let Some(list) = list else { return };
        let mut c = list.walk();
        let ids: Vec<Node> = list
            .named_children(&mut c)
            .filter(|n| n.kind() == "identifier")
            .collect();
        for id in ids {
            self.declare(id, "local", None, self.opts.locals);
        }
    }

    fn walk_opt(&mut self, n: Option<Node>) {
        if let Some(n) = n {
            self.walk(n);
        }
    }

    fn walk_children(&mut self, n: Node) {
        let mut c = n.walk();
        let kids: Vec<Node> = n.named_children(&mut c).collect();
        for k in kids {
            self.walk(k);
        }
    }

    fn scoped(&mut self, n: Node) {
        self.scopes.push(HashMap::new());
        self.walk_children(n);
        self.scopes.pop();
    }

    fn has_define(&self, n: Node) -> bool {
        let mut c = n.walk();
        let found = n.children(&mut c).any(|k| k.kind() == ":=");
        found
    }

    fn walk(&mut self, n: Node) {
        match n.kind() {
            "function_declaration" | "method_declaration" => {
                self.func = n
                    .child_by_field_name("name")
                    .map(|id| self.text(id))
                    .unwrap_or_default();
                self.scopes = vec![HashMap::new()];
                self.declare_params(n.child_by_field_name("receiver"), "receiver", false);
                self.declare_params(n.child_by_field_name("parameters"), "param", false);
                self.declare_params(n.child_by_field_name("result"), "result", false);
                if let Some(body) = n.child_by_field_name("body") {
                    self.walk_children(body);
                }
                self.scopes.clear();
                self.func.clear();
            }
            "func_literal" => {
                self.scopes.push(HashMap::new());
                self.declare_params(n.child_by_field_name("parameters"), "closure_param", true);
                self.declare_params(n.child_by_field_name("result"), "closure_result", true);
                if let Some(body) = n.child_by_field_name("body") {
                    self.walk_children(body);
                }
                self.scopes.pop();
            }
            "block"
            | "if_statement"
            | "for_statement"
            | "expression_switch_statement"
            | "select_statement"
            | "expression_case"
            | "type_case"
            | "default_case"
            | "communication_case" => self.scoped(n),
            "type_switch_statement" => {
                self.scopes.push(HashMap::new());
                self.walk_opt(n.child_by_field_name("initializer"));
                self.walk_opt(n.child_by_field_name("value"));
                self.declare_list(n.child_by_field_name("alias"));
                let mut c = n.walk();
                let cases: Vec<Node> = n
                    .named_children(&mut c)
                    .filter(|k| matches!(k.kind(), "type_case" | "default_case"))
                    .collect();
                for k in cases {
                    self.walk(k);
                }
                self.scopes.pop();
            }
            "short_var_declaration" => {
                self.walk_opt(n.child_by_field_name("right"));
                self.declare_list(n.child_by_field_name("left"));
            }
            "range_clause" | "receive_statement" => {
                self.walk_opt(n.child_by_field_name("right"));
                if self.has_define(n) {
                    self.declare_list(n.child_by_field_name("left"));
                } else {
                    self.walk_opt(n.child_by_field_name("left"));
                }
            }
            "var_spec" | "const_spec" => {
                self.walk_opt(n.child_by_field_name("value"));
                let mut c = n.walk();
                let ids: Vec<Node> = n.children_by_field_name("name", &mut c).collect();
                let ty = n.child_by_field_name("type").map(|t| self.text(t));
                for id in ids {
                    self.declare(id, "local", ty.clone(), self.opts.locals);
                }
            }
            _ => self.walk_children(n),
        }
    }
}

fn analyze(content: &str, opts: Opts) -> Vec<Hit> {
    let mut parser = Parser::new();
    if parser.set_language(&tree_sitter_go::language()).is_err() {
        return vec![];
    }
    let Some(tree) = parser.parse(content, None) else {
        return vec![];
    };
    let mut w = Walker {
        src: content.as_bytes(),
        opts,
        scopes: Vec::new(),
        func: String::new(),
        hits: Vec::new(),
    };
    w.walk(tree.root_node());
    w.hits
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));
    let extra: Vec<String> = args
        .exclude
        .iter()
        .flat_map(|e| ["--glob".to_owned(), format!("!{e}")])
        .collect();
    let extra_refs: Vec<&str> = extra.iter().map(String::as_str).collect();
    let files = rg::files(&target, Some("go"), &extra_refs)?;
    let opts = Opts {
        locals: args.locals,
        include_testing: args.include_testing,
    };

    let mut results: Vec<(String, Hit)> = Vec::new();
    for f in &files {
        let Ok(content) = fs::read_to_string(f) else {
            continue;
        };
        if args.skip_generated {
            let head: Vec<&str> = content.lines().take(20).collect();
            if is_generated(&head) {
                continue;
            }
        }
        let path = normalized_path(f);
        results.extend(
            analyze(&content, opts)
                .into_iter()
                .filter(|h| !args.allow.contains(&h.name))
                .map(|h| (path.clone(), h)),
        );
    }
    results.sort_by(|a, b| (&a.0, a.1.line, a.1.col).cmp(&(&b.0, b.1.line, b.1.col)));

    let truncated = results.len() > args.limit;
    let count = results.len().min(args.limit);
    for (path, h) in results.iter().take(args.limit) {
        emit::emit(
            "shadow.binding",
            json!({
                "path":         path,
                "line":         h.line,
                "col":          h.col,
                "name":         h.name,
                "inner_kind":   h.inner_kind,
                "inner_type":   h.inner_type,
                "outer_kind":   h.outer_kind,
                "outer_line":   h.outer_line,
                "outer_type":   h.outer_type,
                "enclosing_fn": h.enclosing_fn,
            }),
        );
    }
    emit::meta(count, truncated, start);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(src: &str, opts: Opts) -> Vec<(String, &'static str, &'static str)> {
        analyze(src, opts)
            .into_iter()
            .map(|h| (h.name, h.inner_kind, h.outer_kind))
            .collect()
    }

    fn hit(n: &str, i: &'static str, o: &'static str) -> (String, &'static str, &'static str) {
        (n.to_owned(), i, o)
    }

    #[test]
    fn closure_param_shadows_param() {
        let src =
            "package x\nfunc F(ctx context.Context) {\n\tg(func(ctx context.Context) {})\n}\n";
        let hits = analyze(src, Opts::default());
        assert_eq!(hits.len(), 1);
        let h = &hits[0];
        assert_eq!((h.name.as_str(), h.line, h.col), ("ctx", 3, 9));
        assert_eq!(
            (h.inner_kind, h.outer_kind, h.outer_line),
            ("closure_param", "param", 2)
        );
        assert_eq!(h.inner_type.as_deref(), Some("context.Context"));
        assert_eq!(h.enclosing_fn, "F");
    }

    #[test]
    fn closure_param_shadows_receiver_result_and_local() {
        let src = "package x
func (r *R) M() (err error) {
\tv := 1
\tg(func(r int, err error, v string) {})
}
";
        assert_eq!(
            names(src, Opts::default()),
            vec![
                hit("r", "closure_param", "receiver"),
                hit("err", "closure_param", "result"),
                hit("v", "closure_param", "local"),
            ]
        );
    }

    #[test]
    fn closure_result_and_nested_literal() {
        let src = "package x
func F() {
\tg(func(a int) {
\t\th(func() (a int) { return 0 })
\t})
}
";
        assert_eq!(
            names(src, Opts::default()),
            vec![hit("a", "closure_result", "closure_param")]
        );
    }

    #[test]
    fn later_or_sibling_bindings_do_not_count() {
        let src = "package x
func F() {
\tg(func(v int) {})
\tv := 1
\t_ = v
\tif true { w := 1; _ = w }
\tg(func(w int) {})
}
";
        assert!(analyze(src, Opts::default()).is_empty());
    }

    #[test]
    fn testing_params_exempt_by_default() {
        let src = "package x
func TestX(t *testing.T) {
\tt.Run(\"a\", func(t *testing.T) {})
}
func BenchmarkX(b *testing.B) {
\tb.Run(\"a\", func(b *testing.B) {})
}
";
        assert!(analyze(src, Opts::default()).is_empty());
        let all = Opts {
            include_testing: true,
            ..Opts::default()
        };
        assert_eq!(analyze(src, all).len(), 2);
    }

    #[test]
    fn testing_exemption_needs_matching_type() {
        let src = "package x\nfunc F(t int) {\n\tg(func(t *testing.T) {})\n}\n";
        assert_eq!(analyze(src, Opts::default()).len(), 1);
    }

    #[test]
    fn blank_and_unnamed_params_ignored() {
        let src = "package x\nfunc F(_ int, ctx C) {\n\tg(func(_ int, C) {})\n}\n";
        assert!(analyze(src, Opts::default()).is_empty());
    }

    #[test]
    fn locals_only_with_flag() {
        let src = "package x
func F(err error) {
\tif x, err := g(); err != nil { _ = x }
\tfor i, v := range xs { var err error; _, _, _ = i, v, err }
\tswitch err := err.(type) { default: _ = err }
\tselect { case err := <-ch: _ = err }
}
";
        assert!(analyze(src, Opts::default()).is_empty());
        let got = names(
            src,
            Opts {
                locals: true,
                ..Opts::default()
            },
        );
        assert_eq!(got, vec![hit("err", "local", "param"); 4]);
    }

    #[test]
    fn redeclare_in_same_scope_is_not_shadow() {
        let src = "package x\nfunc F() {\n\ta, err := f()\n\tb, err := f()\n\t_, _ = a, b\n}\n";
        assert!(analyze(
            src,
            Opts {
                locals: true,
                ..Opts::default()
            }
        )
        .is_empty());
    }

    #[test]
    fn package_level_names_ignored() {
        let src = "package x\nvar ctx C\nvar H = func(ctx C) {}\n";
        assert!(analyze(
            src,
            Opts {
                locals: true,
                ..Opts::default()
            }
        )
        .is_empty());
    }
}
