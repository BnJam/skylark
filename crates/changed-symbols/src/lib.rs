use serde_json::json;
use skylark_core::{emit, git, rg, ts, utils::*};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    #[arg(long)]
    pub staged: bool,
    #[arg(long, default_value = "HEAD")]
    pub base: String,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let repo = std::env::current_dir()?;

    let (_, _, ok) = git::run_raw(&repo, &["rev-parse", "--git-dir"])?;
    anyhow::ensure!(ok, "Not a git repository");

    if !args.staged {
        let (_, _, base_ok) = git::run_raw(&repo, &["rev-parse", "--verify", &args.base])?;
        if !base_ok {
            emit::meta(0, false, start);
            return Ok(());
        }
    }

    let mut diff_cmd = vec!["diff", "--unified=0", "--diff-filter=ACMR"];
    if args.staged {
        diff_cmd.push("--cached");
    } else {
        diff_cmd.push(args.base.as_str());
    }
    let diff_out = git::run(&repo, &diff_cmd)?;

    let hunks = parse_diff_hunks(&diff_out);

    let mut seen: HashSet<String> = HashSet::new();
    let mut count = 0;

    for (file, ranges) in &hunks {
        emit_file_symbols(file, ranges, &mut seen, &mut count);
    }

    emit::meta(count, false, start);
    Ok(())
}

fn parse_diff_hunks(diff: &str) -> HashMap<String, Vec<(u64, u64)>> {
    let mut hunks: HashMap<String, Vec<(u64, u64)>> = HashMap::new();
    let mut current_file = String::new();

    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("+++ b/") {
            current_file = rest.to_owned();
        } else if line.starts_with("@@") && !current_file.is_empty() {
            if let Some((start_l, count)) = parse_hunk(line) {
                if count > 0 {
                    hunks
                        .entry(current_file.clone())
                        .or_default()
                        .push((start_l, start_l + count - 1));
                }
            }
        }
    }

    hunks
}

fn emit_file_symbols(
    file: &str,
    ranges: &[(u64, u64)],
    seen: &mut HashSet<String>,
    count: &mut usize,
) {
    let path = std::path::Path::new(file);
    if !path.exists() {
        return;
    }

    let in_range = |line: u64| ranges.iter().any(|(s, e)| line >= *s && line <= *e);

    if let Ok(syms) = ts::symbols(path) {
        if !syms.is_empty() {
            for sym in &syms {
                if !in_range(sym.start_line as u64) {
                    continue;
                }
                let key = format!("{}:{}:{}", file, sym.name, sym.start_line);
                if !seen.insert(key) {
                    continue;
                }
                emit::emit(
                    "changed-symbols.symbol",
                    json!({
                        "path":       file,
                        "name":       sym.name,
                        "kind":       sym.kind,
                        "line":       sym.start_line,
                        "start_line": sym.start_line,
                        "end_line":   sym.end_line,
                    }),
                );
                *count += 1;
            }
            return;
        }
    }

    // rg fallback
    let matches = match rg::search_json(path, SYMBOL_PATTERN, true, None, &[]) {
        Ok(m) => m,
        Err(_) => return,
    };
    for m in &matches {
        if !in_range(m.line) {
            continue;
        }
        let name = extract_name(&m.text);
        let key = format!("{file}:{name}:{}", m.line);
        if !seen.insert(key) {
            continue;
        }
        emit::emit(
            "changed-symbols.symbol",
            json!({
                "path":       file,
                "name":       name,
                "kind":       symbol_kind(&m.text),
                "line":       m.line,
                "start_line": m.line,
                "end_line":   m.line,
            }),
        );
        *count += 1;
    }
}

fn parse_hunk(line: &str) -> Option<(u64, u64)> {
    let after = line.split('+').nth(1)?;
    let spec = after.split_whitespace().next()?;
    if let Some((s, c)) = spec.split_once(',') {
        Some((s.parse().ok()?, c.parse().ok()?))
    } else {
        Some((spec.parse().ok()?, 1))
    }
}
