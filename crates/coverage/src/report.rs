// Coverage report ingestion: skylark never *computes* coverage — it parses
// instrumented reports produced by your language's native tooling
// (run the tests, get ground truth, skylark streams it as NDJSON).

use skylark_core::rg;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Per-function coverage data from formats that carry function entries
/// (lcov `FN:`/`FNDA:` lines).
#[derive(Debug, PartialEq)]
pub struct FnCov {
    pub name: String,
    pub start_line: usize,
    pub hits: usize,
}

#[derive(Debug, PartialEq)]
pub struct FileCoverage {
    pub path: String,
    pub lines_total: usize,
    pub lines_hit: usize,
    pub fns: Vec<FnCov>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Lcov,
    GoProfile,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Format::Lcov => "lcov",
            Format::GoProfile => "go-profile",
        }
    }
}

/// Auto-detect the report format from content (report file names vary by
/// tooling; content is the reliable signal).
pub fn detect_format(content: &str) -> Option<Format> {
    // lcov tracefile: records contain `SF:` … `end_of_record`
    if content.contains("SF:") || content.contains("end_of_record") {
        return Some(Format::Lcov);
    }
    // Go cover profile: `mode: set|count|atomic` header
    content
        .lines()
        .take(2)
        .any(|l| l.trim_start().starts_with("mode:"))
        .then_some(Format::GoProfile)
}

// ---------------------------------------------------------------------------
// lcov tracefile parser
// ---------------------------------------------------------------------------

/// Parse an lcov tracefile (c8/nyc, `cargo llvm-cov --lcov`, tarpaulin
/// `--out Lcov`, coverage.py lcov reports, …) into per-file records.
///
/// Supported lines: `SF:`, `FN:`, `FNDA:`, `DA:`, `LF:`, `LH:`. Line totals
/// come from `DA:` pairs when present (more reliable than LF/LH across
/// merging tools); `FN`/`FNDA` pairs become per-function entries.
fn parse_lcov(content: &str) -> Vec<FileCoverage> {
    let mut files: Vec<FileCoverage> = Vec::new();
    let mut cur_sf: Option<String> = None;
    // FN start-line → name (one entry per function in this record)
    let mut fns: Vec<(usize, String)> = Vec::new();
    let mut fn_hits: HashMap<String, usize> = HashMap::new(); // name → max FNDA count
    let mut da: Vec<usize> = Vec::new(); // per-line hit counts, in file order
    let mut lf: Option<usize> = None;
    let mut lh: Option<usize> = None;

    let flush = |files: &mut Vec<FileCoverage>,
                 cur_sf: &mut Option<String>,
                 fns: &mut Vec<(usize, String)>,
                 fn_hits: &mut HashMap<String, usize>,
                 da: &mut Vec<usize>,
                 lf: &mut Option<usize>,
                 lh: &mut Option<usize>| {
        if let Some(path) = cur_sf.take() {
            let (total, hit) = if da.is_empty() {
                (lf.unwrap_or(0), lh.unwrap_or(0))
            } else {
                (da.len(), da.iter().filter(|c| **c > 0).count())
            };
            let mut fnc: Vec<FnCov> = fns
                .iter()
                .map(|(start, name)| FnCov {
                    name: name.clone(),
                    start_line: *start,
                    hits: fn_hits.get(name).copied().unwrap_or(0),
                })
                .collect();
            if fnc.is_empty() && !fn_hits.is_empty() {
                // FNDA without FN records (some generators): name-only entries
                fnc = fn_hits
                    .iter()
                    .map(|(name, hits)| FnCov {
                        name: name.clone(),
                        start_line: 0,
                        hits: *hits,
                    })
                    .collect();
            }
            fnc.sort_by(|a, b| a.start_line.cmp(&b.start_line).then(a.name.cmp(&b.name)));
            files.push(FileCoverage {
                path,
                lines_total: total,
                lines_hit: hit,
                fns: fnc,
            });
        }
        fns.clear();
        fn_hits.clear();
        da.clear();
        *lf = None;
        *lh = None;
    };

    for raw in content.lines() {
        let line = raw.trim_end();
        if line.is_empty() {
            continue;
        }
        if line == "end_of_record" {
            flush(
                &mut files,
                &mut cur_sf,
                &mut fns,
                &mut fn_hits,
                &mut da,
                &mut lf,
                &mut lh,
            );
            continue;
        }
        if let Some(rest) = line.strip_prefix("SF:") {
            cur_sf = Some(rest.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("FN:") {
            // `FN:start,end,name` (newer lcov) or `FN:start,name` (older)
            let mut parts = rest.splitn(3, ',');
            let start = parts.next().unwrap_or("").parse::<usize>().unwrap_or(0);
            let rest2 = parts.next().unwrap_or("");
            let name = parts.next().unwrap_or(rest2);
            fns.push((start, name.to_owned()));
        } else if let Some(rest) = line.strip_prefix("FNDA:") {
            // `FNDA:count,name[,md5]`
            let mut parts = rest.split(',');
            let count = parts.next().unwrap_or("").parse::<usize>().unwrap_or(0);
            if let Some(name) = parts.next() {
                let entry = fn_hits.entry(name.to_owned()).or_insert(0);
                *entry = (*entry).max(count);
            }
        } else if let Some(rest) = line.strip_prefix("DA:") {
            // `DA:<line>,<count>[,checksum]`
            let mut parts = rest.split(',');
            if let (Some(_line_no), Some(hits)) = (parts.next(), parts.next()) {
                da.push(hits.trim().parse::<usize>().unwrap_or(0));
            }
        } else if let Some(rest) = line.strip_prefix("LF:") {
            lf = rest.trim().parse::<usize>().ok();
        } else if let Some(rest) = line.strip_prefix("LH:") {
            lh = rest.trim().parse::<usize>().ok();
        }
        // BRDA/BRF/BRH and unknown lines are ignored
    }
    // tolerate a missing trailing end_of_record
    flush(
        &mut files,
        &mut cur_sf,
        &mut fns,
        &mut fn_hits,
        &mut da,
        &mut lf,
        &mut lh,
    );
    files
}

// ---------------------------------------------------------------------------
// Go cover profile parser (`go test -coverprofile=coverage.out`)
// ---------------------------------------------------------------------------

/// Parse a Go cover profile. Statements are the unit (`numStmts` per block,
/// hit when `count > 0`). This format carries no function names.
fn parse_go_profile(content: &str) -> Vec<FileCoverage> {
    // <path>:<startLine>.<startCol>,<endLine>.<endCol> <numStmts> <count>
    let mut map: HashMap<String, (usize, usize)> = HashMap::new(); // path → (total, hit)
    for raw in content.lines() {
        let line = raw.trim_end();
        if line.is_empty() || line.trim().starts_with("mode:") {
            continue;
        }
        let Some(sep) = line.rfind(':') else {
            continue;
        };
        let file = &line[..sep];
        let rest = &line[sep + 1..];
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        if tokens.len() < 3 {
            continue; // block range, numStmts and count are all required
        }
        let num_stmts = match tokens[tokens.len() - 2].parse::<usize>() {
            Ok(n) => n,
            Err(_) => continue,
        };
        let count = match tokens[tokens.len() - 1].parse::<usize>() {
            Ok(c) => c,
            Err(_) => continue,
        };
        let entry = map.entry(file.to_owned()).or_insert((0, 0));
        entry.0 += num_stmts;
        if count > 0 {
            entry.1 += num_stmts;
        }
    }
    map.into_iter()
        .map(|(path, (total, hit))| FileCoverage {
            path,
            lines_total: total,
            lines_hit: hit,
            fns: Vec::new(),
        })
        .collect()
}

pub fn parse_report(content: &str, format: Format) -> Vec<FileCoverage> {
    match format {
        Format::Lcov => parse_lcov(content),
        Format::GoProfile => parse_go_profile(content),
    }
}

// ---------------------------------------------------------------------------
// Discovery
// ---------------------------------------------------------------------------

/// Report file basename candidates skylark looks for. Reports are almost always
/// gitignored, so discovery deliberately runs with `--no-ignore`; format is
/// then confirmed from file content, so name variants keep working.
fn is_report_candidate(name_lower: &str) -> bool {
    let is_lcov = (name_lower.contains("lcov")
        && (name_lower.ends_with(".info") || name_lower.ends_with(".lcov")))
        || name_lower == "coverage.info";
    let is_go = name_lower == "cover.out" || name_lower == "coverage.out";
    is_lcov || is_go
}

/// Discover candidate coverage reports under `target`. Reports are typically
/// gitignored artifacts, so ignore rules are deliberately bypassed here
/// (this does not scan source — only report-format file names are matched).
pub fn discover_reports(target: &Path) -> Vec<PathBuf> {
    let Ok(listed) = rg::files(target, None, &["--no-ignore"]) else {
        return Vec::new();
    };
    listed
        .into_iter()
        .filter(|f| {
            f.file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .is_some_and(|name| is_report_candidate(&name))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_lcov() {
        assert_eq!(
            detect_format("SF:src/a.rs\nDA:1,1\nend_of_record\n"),
            Some(Format::Lcov)
        );
    }

    #[test]
    fn test_detect_go_profile() {
        assert_eq!(
            detect_format("mode: set\napp/main.go:9.11,11.7 2 1\n"),
            Some(Format::GoProfile)
        );
    }

    #[test]
    fn test_detect_unknown() {
        assert_eq!(detect_format("<coverage>\n</coverage>\n"), None);
    }

    #[test]
    fn test_parse_lcov_fn_and_da() {
        let lcov = "SF:src/lib.rs\n\
                    FN:4,8,calculate\nFN:10,14,transform\n\
                    FNDA:3,calculate\nFNDA:0,transform\n\
                    DA:4,3\nDA:5,3\nDA:10,0\n\
                    LF:3\nLH:2\n\
                    end_of_record\n";
        let files = parse_lcov(lcov);
        assert_eq!(files.len(), 1);
        let f = &files[0];
        assert_eq!(f.path, "src/lib.rs");
        assert_eq!(f.lines_total, 3);
        assert_eq!(f.lines_hit, 2);
        assert_eq!(f.fns.len(), 2);
        assert_eq!(f.fns[0].name, "calculate");
        assert_eq!(f.fns[0].start_line, 4);
        assert_eq!(f.fns[0].hits, 3);
        assert_eq!(f.fns[1].name, "transform");
        assert_eq!(f.fns[1].hits, 0);
    }

    #[test]
    fn test_parse_lcov_old_fn_format_and_missing_eor() {
        // older lcov: FN:line,name (no end line); missing trailing end_of_record
        let lcov = "SF:src/a.py\nFN:7,helper\nFNDA:1,helper\nDA:7,1\nend_of_record";
        let files = parse_lcov(lcov);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].fns[0].name, "helper");
        assert_eq!(files[0].lines_total, 1);
        assert_eq!(files[0].lines_hit, 1);
    }

    #[test]
    fn test_parse_go_profile_statement_counts() {
        let go = "mode: set\n\
                  app/main.go:9.11,11.7 2 1\n\
                  app/main.go:12.3,15.4 3 0\n\
                  lib/x.go:1.1,2.2 1 1\n";
        let files = parse_go_profile(go);
        assert_eq!(files.len(), 2);
        let main = files.iter().find(|f| f.path == "app/main.go").unwrap();
        assert_eq!(main.lines_total, 5);
        assert_eq!(main.lines_hit, 2);
        assert!(main.fns.is_empty(), "go profiles carry no function data");
    }

    #[test]
    fn test_report_candidate_names() {
        assert!(is_report_candidate("lcov.info"));
        assert!(is_report_candidate("coverage-lcov.info"));
        assert!(is_report_candidate("out.lcov"));
        assert!(is_report_candidate("coverage.info"));
        assert!(is_report_candidate("cover.out"));
        assert!(is_report_candidate("coverage.out"));
        assert!(!is_report_candidate("coverage.html"));
        assert!(!is_report_candidate("src.rs"));
        assert!(!is_report_candidate("coverage.json"));
    }
}
