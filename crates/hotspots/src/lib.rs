use serde_json::json;
use skylark_core::{emit, git, rg, utils::*};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    pub path: Option<PathBuf>,
    #[arg(long)]
    pub since: Option<String>,
    #[arg(long, default_value = "2")]
    pub min_churn: usize,
    #[arg(long = "type")]
    pub file_type: Option<String>,
    #[arg(long, default_value = "50")]
    pub limit: usize,
    /// Include files normally excluded by ignore rules (.gitignore, build output dirs)
    #[arg(long)]
    pub no_ignore: bool,
}

fn match_fn_line(line: &str, lang: &Lang) -> Option<String> {
    let t = line.trim();
    let name = match lang {
        Lang::Rust => regex::Regex::new(r"^(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)")
            .ok()?
            .captures(t)
            .map(|c| c[1].to_owned()),
        Lang::Go => regex::Regex::new(r"^func\s+(?:\([^)]*\)\s+)?(\w+)\s*\(")
            .ok()?
            .captures(t)
            .map(|c| c[1].to_owned()),
        Lang::Python => regex::Regex::new(r"^(?:async\s+)?def\s+(\w+)\s*\(")
            .ok()?
            .captures(t)
            .map(|c| c[1].to_owned()),
        Lang::Bash => regex::Regex::new(r"^(?:function\s+(\w+)\s*[({]|(\w+)\s*\(\s*\)\s*\{)")
            .ok()?
            .captures(t)
            .and_then(|c| c.get(1).or_else(|| c.get(2)).map(|m| m.as_str().to_owned())),
        Lang::JsTs => {
            let re_fn =
                regex::Regex::new(r"^(?:export\s+)?(?:async\s+)?function\s+(\w+)\s*\(").ok()?;
            let re_arr = regex::Regex::new(
                r"^(?:export\s+)?(?:const|let|var)\s+(\w+)\s*=\s*(?:async\s+)?\(?",
            )
            .ok()?;
            re_fn.captures(t).map(|c| c[1].to_owned()).or_else(|| {
                if t.contains("=>") {
                    re_arr.captures(t).map(|c| c[1].to_owned())
                } else {
                    None
                }
            })
        }
    }?;
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

#[derive(Default)]
struct ChurnStats {
    churn: usize,
    fix_count: usize,
    min_ts: i64,
    max_ts: i64,
}

fn is_fix(msg: &str) -> bool {
    let l = msg.to_lowercase();
    l.starts_with("fix")
        || l.starts_with("hotfix")
        || l.starts_with("revert")
        || l.starts_with("patch")
        || l.starts_with("bug")
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));
    let repo = std::env::current_dir()?;

    let commits = git_log_for_hotspots(&repo, &target, args.since.as_deref());
    let churn_map = collect_churn_map(&commits);

    let extra: &[&str] = if args.no_ignore {
        &["--no-ignore"]
    } else {
        &[]
    };
    let files = rg::files(&target, args.file_type.as_deref(), extra).unwrap_or_default();
    let mut results: Vec<serde_json::Value> = Vec::with_capacity(files.len());
    for f in &files {
        let path_str = f.to_string_lossy().into_owned();
        let lookup = file_lookup_key(f, &repo);
        let Some(stats) = churn_map.get(&lookup) else {
            continue;
        };
        if stats.churn < args.min_churn {
            continue;
        }
        results.push(hotspot_record(&path_str, f, stats));
    }

    results.sort_by(|a, b| {
        b["score"]
            .as_u64()
            .unwrap_or(0)
            .cmp(&a["score"].as_u64().unwrap_or(0))
    });

    let truncated = results.len() > args.limit;
    let count = results.len().min(args.limit);
    for r in results.iter().take(args.limit) {
        emit::emit("hotspots.file", r);
    }

    emit::meta(count, truncated, start);
    Ok(())
}

/// Single `git log` pass — returns commits for the churn window, or empty on failure.
fn git_log_for_hotspots(
    repo: &std::path::Path,
    target: &std::path::Path,
    since: Option<&str>,
) -> Vec<git::Commit> {
    match git::log(
        repo,
        git::LogArgs {
            path: Some(target),
            since,
            name_only: true,
            limit: None,
            author: None,
        },
    ) {
        Ok(c) => c,
        Err(e) => {
            emit::warn(&format!("git log failed, skipping churn analysis: {e}"));
            Vec::new()
        }
    }
}

/// Aggregate per-file churn + fix counts and timestamp span from a commit stream.
fn collect_churn_map(commits: &[git::Commit]) -> HashMap<String, ChurnStats> {
    let mut map: HashMap<String, ChurnStats> = HashMap::new();
    for c in commits {
        let fix = is_fix(&c.message);
        for f in &c.files {
            let ps = f.to_string_lossy().into_owned();
            let s = map.entry(ps).or_default();
            s.churn += 1;
            if fix {
                s.fix_count += 1;
            }
            if s.min_ts == 0 || c.timestamp < s.min_ts {
                s.min_ts = c.timestamp;
            }
            if c.timestamp > s.max_ts {
                s.max_ts = c.timestamp;
            }
        }
    }
    map
}

/// Normalise a path returned by `rg::files` into the repo-relative key used by
/// `git log --name-only` so churn lookups always line up.
fn file_lookup_key(f: &std::path::Path, repo: &std::path::Path) -> String {
    let path_str = f.to_string_lossy().into_owned();
    if f.is_absolute() {
        f.strip_prefix(repo)
            .map(|r| r.to_string_lossy().into_owned())
            .unwrap_or_else(|_| path_str.strip_prefix("./").unwrap_or(&path_str).to_owned())
    } else {
        path_str.strip_prefix("./").unwrap_or(&path_str).to_owned()
    }
}

/// Build the `hotspots.file` NDJSON record for a single file.
fn hotspot_record(path_str: &str, path: &std::path::Path, stats: &ChurnStats) -> serde_json::Value {
    let fix_ratio = if stats.churn > 0 {
        (stats.fix_count as f64 / stats.churn as f64 * 100.0).round() / 100.0
    } else {
        0.0
    };
    let spread_days = if stats.churn > 1 && stats.max_ts > stats.min_ts {
        (stats.max_ts - stats.min_ts) / 86400
    } else {
        0
    };
    let (max_cyclo, fn_count) = compute_file_complexity(path);
    let score = stats.churn * max_cyclo;
    json!({
        "path":               path_str,
        "churn":              stats.churn,
        "fix_ratio":          fix_ratio,
        "churn_spread_days":  spread_days,
        "max_cyclomatic":     max_cyclo,
        "function_count":     fn_count,
        "score":              score,
    })
}

fn compute_file_complexity(path: &std::path::Path) -> (usize, usize) {
    let Some(lang) = Lang::detect(path) else {
        return loc_proxy(path);
    };
    let Ok(content) = fs::read_to_string(path) else {
        return (1, 0);
    };
    let lines: Vec<&str> = content.lines().collect();
    let mut max_cyclo = 0usize;
    let mut fn_count = 0usize;

    for (i, line) in lines.iter().enumerate() {
        let Some(_) = match_fn_line(line, &lang) else {
            continue;
        };
        let end = match lang {
            Lang::Python => find_end_indent(&lines, i),
            _ => find_end_brace(&lines, i),
        };
        let body = lines[i.min(lines.len())..end.min(lines.len())].join("\n");
        let cyclo = 1 + branch_count(&body);
        if cyclo > max_cyclo {
            max_cyclo = cyclo;
        }
        fn_count += 1;
    }

    if fn_count == 0 {
        loc_proxy(path)
    } else {
        (max_cyclo, fn_count)
    }
}

/// Files with no parseable functions (lockfiles, JSON manifests, markdown, …)
/// contribute no complexity signal: a large line count is not complexity.
/// Returning `(0, 0)` zeroes their churn×complexity score.
fn loc_proxy(_path: &std::path::Path) -> (usize, usize) {
    (0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_loc_proxy_yields_no_complexity_signal() {
        // A large non-source file (lockfile, manifest, markdown) must not
        // fabricate max_cyclomatic from its line count.
        let dir = std::env::temp_dir().join(format!(
            "skylark-hotspots-loc-proxy-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let lockfile = dir.join("package-lock.json");
        let body = "x\n".repeat(4_000);
        std::fs::write(&lockfile, body).unwrap();

        let (max_cyclo, fn_count) = loc_proxy(&lockfile);
        assert_eq!(max_cyclo, 0);
        assert_eq!(fn_count, 0);
        let score = 20 * max_cyclo; // churn × max_cyclomatic
        assert_eq!(score, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
