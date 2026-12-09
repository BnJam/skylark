mod report;

use report::FileCoverage;
use serde_json::json;
use skylark_core::emit;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Directory to scan for coverage reports (default: current directory)
    pub path: Option<PathBuf>,
    /// Parse this specific coverage report file instead of discovering reports
    #[arg(long)]
    pub report: Option<PathBuf>,
    #[arg(long, default_value = "500")]
    pub limit: usize,
}

/// `SF:`/block paths inside reports may be absolute (some tools emit absolute
/// paths) — project them into `target`-relative paths for stable merge keys.
fn normalize_report_path(raw: &str, target: &Path) -> String {
    let cleaned = raw.trim().replace('\\', "/");
    let p = PathBuf::from(&cleaned);
    if p.is_absolute() {
        if let Ok(rel) = p.strip_prefix(target) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    cleaned
}

/// Merge an incoming report's records into the aggregate map. Multiple
/// tracefiles (e.g. CI shards) union: max totals, max hit counts, max
/// function hits keyed by name.
fn merge_file(map: &mut HashMap<String, FileCoverage>, fc: FileCoverage) {
    let entry = map.entry(fc.path.clone()).or_insert_with(|| FileCoverage {
        path: fc.path.clone(),
        lines_total: 0,
        lines_hit: 0,
        fns: Vec::new(),
    });
    entry.lines_total = entry.lines_total.max(fc.lines_total);
    entry.lines_hit = entry.lines_hit.max(fc.lines_hit);
    for f in fc.fns {
        if let Some(existing) = entry.fns.iter_mut().find(|e| e.name == f.name) {
            existing.hits = existing.hits.max(f.hits);
            if existing.start_line == 0 {
                existing.start_line = f.start_line;
            }
        } else {
            entry.fns.push(f);
        }
    }
}

/// Skylark coverage ingests instrumented reports from the language's native
/// tooling and streams them as NDJSON. Skylark never estimates or computes
/// coverage: without a report it says so and points at the native command.
pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));

    let report_paths: Vec<PathBuf> = match &args.report {
        Some(r) => vec![r.clone()],
        None => report::discover_reports(&target),
    };

    if report_paths.is_empty() {
        emit::warn("no coverage report found — skylark does not estimate coverage; run your language's tooling (cargo llvm-cov --lcov, go test -coverprofile=coverage.out, c8/nyc --reporter=lcov, pytest --cov --cov-report=lcov) then re-run or pass the file with --report");
        emit::meta(0, false, start);
        return Ok(());
    }

    let mut merged: HashMap<String, FileCoverage> = HashMap::new();
    let mut seen: Vec<String> = Vec::new();
    let mut unreadable = 0usize;
    let mut unparsed = 0usize;

    for rp in &report_paths {
        let Ok(content) = std::fs::read_to_string(rp) else {
            unreadable += 1;
            continue;
        };
        let Some(format) = report::detect_format(&content) else {
            unparsed += 1;
            continue;
        };
        let label = format.label().to_owned();
        if !seen.contains(&label) {
            seen.push(label);
        }
        for fc in report::parse_report(&content, format) {
            let path = normalize_report_path(&fc.path, &target);
            let mut fc = fc;
            fc.path = path;
            merge_file(&mut merged, fc);
        }
    }

    if merged.is_empty() {
        if unreadable > 0 || unparsed > 0 {
            emit::warn("coverage report candidates found but none could be parsed (supported formats: lcov, go-profile)");
        }
        emit::meta(0, false, start);
        return Ok(());
    }

    // Sort for deterministic output: least-covered files first, then by path.
    let mut files: Vec<FileCoverage> = merged.into_values().collect();
    files.sort_by(|a, b| {
        (a.lines_hit, std::cmp::Reverse(a.lines_total))
            .cmp(&(b.lines_hit, std::cmp::Reverse(b.lines_total)))
            .then_with(|| a.path.cmp(&b.path))
    });

    let file_count = files.len();
    let mut total_lines = 0usize;
    let mut hit_lines = 0usize;
    for f in &files {
        total_lines += f.lines_total;
        hit_lines += f.lines_hit;
    }
    let coverage_pct = if total_lines > 0 {
        (hit_lines as f64 / total_lines as f64 * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let mut fns_total = 0usize;
    let mut fns_tested = 0usize;
    for f in &files {
        fns_total += f.fns.len();
        fns_tested += f.fns.iter().filter(|g| g.hits > 0).count();
    }

    // File records first (always available), then function records when the
    // format provides them.
    let mut emitted = 0usize;
    for f in files.iter().take(args.limit) {
        emit::emit(
            "coverage.file",
            json!({
                "path":        f.path,
                "lines_total": f.lines_total,
                "lines_hit":   f.lines_hit,
                "coverage": if f.lines_total > 0 {
                    (f.lines_hit as f64 / f.lines_total as f64 * 1000.0).round() / 10.0
                } else {
                    0.0
                },
            }),
        );
        emitted += 1;
    }

    for f in &files {
        if emitted >= args.limit {
            break;
        }
        for fnc in &f.fns {
            if emitted >= args.limit {
                break;
            }
            emit::emit(
                "coverage.fn",
                json!({
                    "name":       fnc.name,
                    "path":       f.path,
                    "start_line": fnc.start_line,
                    "hits":       fnc.hits,
                    "tested":     fnc.hits > 0,
                }),
            );
            emitted += 1;
        }
    }

    let untested: Vec<String> = files
        .iter()
        .filter(|f| f.lines_hit == 0)
        .take(100)
        .map(|f| f.path.clone())
        .collect();

    emit::emit(
        "coverage.summary",
        json!({
            "reports_found":  report_paths.len() - unreadable,
            "formats":        seen,
            "files":          file_count,
            "lines_total":    total_lines,
            "lines_hit":      hit_lines,
            "coverage_pct":   coverage_pct,
            "fns_total":      fns_total,
            "fns_tested":     fns_tested,
            "untested_files": untested,
        }),
    );

    emit::meta(emitted, emitted >= args.limit, start);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_report_path_strips_target_prefix() {
        let target = Path::new("/repo");
        assert_eq!(
            normalize_report_path("/repo/src/lib.rs", target),
            "src/lib.rs"
        );
        // absolute outside target stays as-is
        assert_eq!(
            normalize_report_path("/elsewhere/lib.rs", target),
            "/elsewhere/lib.rs"
        );
        // relative paths pass through
        assert_eq!(normalize_report_path("src/lib.rs", target), "src/lib.rs");
    }

    #[test]
    fn test_merge_unions_hits_and_functions() {
        let mut map = HashMap::new();
        merge_file(
            &mut map,
            FileCoverage {
                path: "src/lib.rs".into(),
                lines_total: 5,
                lines_hit: 2,
                fns: vec![report::FnCov {
                    name: "calculate".into(),
                    start_line: 4,
                    hits: 0,
                }],
            },
        );
        merge_file(
            &mut map,
            FileCoverage {
                path: "src/lib.rs".into(),
                lines_total: 5,
                lines_hit: 4,
                fns: vec![report::FnCov {
                    name: "calculate".into(),
                    start_line: 4,
                    hits: 3,
                }],
            },
        );
        let merged = &map["src/lib.rs"];
        assert_eq!(merged.lines_total, 5);
        assert_eq!(merged.lines_hit, 4);
        assert_eq!(merged.fns.len(), 1);
        assert_eq!(merged.fns[0].hits, 3);
    }
}
