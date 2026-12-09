mod classify;
mod collect;
mod output;

use callgraph::{build_graph, find_value_refs, FuncInfo};
use skylark_core::{emit, rg, ts};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Directory to analyse (default: current directory)
    pub path: Option<PathBuf>,
    /// Restrict to one language extension (rs, go, py, ts, tsx, js, jsx, sh, bash)
    #[arg(long = "type")]
    pub file_type: Option<String>,
    /// Also flag public/exported functions with no internal callers
    #[arg(long)]
    pub include_exported: bool,
    /// Treat any function whose name matches this regex as an entry point
    /// (never dead). Repeatable. Combined with the built-in entry-point list
    /// and framework-aware patterns. Use anchored patterns for precision.
    #[arg(long = "entry-regex", action = clap::ArgAction::Append)]
    pub entry_regex: Vec<String>,
    /// Path to a file containing one entry-point regex per line (comment lines
    /// starting with `#` are ignored). Read once at startup; combined with
    /// `--entry-regex` flags and built-in patterns.
    #[arg(long = "entry-file")]
    pub entry_file: Option<PathBuf>,
    /// Disable the built-in framework-aware entry-point patterns
    /// (e.g. `@app.route`, `Router::route`, `@RestController`, `app.get`).
    /// When set, only `main`, language-specific test/entry conventions, and
    /// any `--entry-regex`/`--entry-file` patterns are honoured.
    #[arg(long)]
    pub no_framework_patterns: bool,
    #[arg(long, default_value = "200")]
    pub limit: usize,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));

    let rg_type = args.file_type.as_deref().map(classify::to_rg_type);
    let files = rg::files(&target, rg_type.as_deref(), &[])?;
    if files.is_empty() {
        emit::meta(0, false, start);
        return Ok(());
    }

    let all_syms = collect::collect_symbols(&files);
    if all_syms.is_empty() {
        emit::meta(0, false, start);
        return Ok(());
    }

    // Build the call graph once (callgraph does the work — we just consume it
    // instead of re-running rg per symbol like the old refcount path did).
    let graph = build_graph(&target, args.file_type.as_deref())?;
    let entry_regexes = classify::compile_entry_regexes(
        &args.entry_regex,
        &args.entry_file,
        !args.no_framework_patterns,
    )
    .map_err(|e| anyhow::anyhow!(e))?;

    let contents: HashMap<String, String> = files
        .iter()
        .filter_map(|f| {
            let content = fs::read_to_string(f).ok()?;
            Some((f.to_string_lossy().into_owned(), content))
        })
        .collect();

    let dead: Vec<&ts::TsSymbol> = all_syms
        .iter()
        .filter(|s| {
            classify::is_dead_candidate(s, args.include_exported, &graph.fan_in, &entry_regexes)
                && (args.include_exported || !classify::declared_public(s, &contents))
                && !classify::has_test_attribute(s, &contents)
        })
        .collect();

    let defs: Vec<FuncInfo> = dead
        .iter()
        .map(|s| FuncInfo {
            file: s.path.clone(),
            name: s.name.clone(),
            start_line: s.start_line,
            end_line: s.end_line,
        })
        .collect();
    let names: HashSet<String> = dead.iter().map(|s| s.name.clone()).collect();
    let value_refs = find_value_refs(&defs, &contents, &names);
    let dead: Vec<&ts::TsSymbol> = dead
        .into_iter()
        .filter(|s| !value_refs.contains(&s.name))
        .collect();

    let dead_sorted = classify::sort_dead_candidates(dead);
    let truncated = dead_sorted.len() > args.limit;
    let count = dead_sorted.len().min(args.limit);

    for s in dead_sorted.iter().take(args.limit) {
        let fan_out = output::lookup_fan_out(s, &graph.fan_out);
        output::emit_dead_fn(s, fan_out);
    }

    output::emit_dead_summary(all_syms.len(), dead_sorted.len(), truncated);
    emit::warn("results are candidates only — skylark traces plain calls, imported calls, receiver calls like this.X(), and functions passed as values, but functions invoked via reflection, dynamic dispatch, FFI, framework registration, or through an interface/abstract signature skylark cannot resolve will still appear dead");
    emit::meta(count, truncated, start);
    Ok(())
}
