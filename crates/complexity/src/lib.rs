use serde_json::json;
use skylark_core::{emit, rg, ts, utils::*};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    pub path: Option<PathBuf>,
    #[arg(long = "type")]
    pub file_type: Option<String>,
    /// Exclude files matching glob pattern (repeatable)
    #[arg(long)]
    pub exclude: Vec<String>,
    /// Skip files marked generated (`Code generated ... DO NOT EDIT`, `@generated`)
    #[arg(long)]
    pub skip_generated: bool,
    #[arg(long, default_value = "1")]
    pub min: usize,
    #[arg(long)]
    pub sort: bool,
    #[arg(long, default_value = "200")]
    pub limit: usize,
}

struct FuncMetrics {
    path: String,
    name: String,
    kind: String,
    start_line: usize,
    end_line: usize,
    loc: usize,
    cyclomatic: usize,
    cognitive: usize,
}

fn cyclomatic(body: &str) -> usize {
    1 + branch_re().find_iter(body).count()
}

fn cognitive(body: &str) -> usize {
    let re = branch_re();
    let mut depth = 0i32;
    let mut score = 0usize;
    for line in body.lines() {
        for ch in line.chars() {
            match ch {
                '{' => depth += 1,
                '}' if depth > 0 => depth -= 1,
                _ => {}
            }
        }
        for _ in re.find_iter(line) {
            score += 1 + depth.max(0) as usize;
        }
    }
    score
}

/// True when the file header carries a generated-code marker.
fn is_generated(lines: &[&str]) -> bool {
    lines.iter().take(20).any(|l| {
        (l.contains("Code generated") && l.contains("DO NOT EDIT")) || l.contains("@generated")
    })
}

fn risk_label(v: usize) -> &'static str {
    match v {
        1..=5 => "low",
        6..=10 => "moderate",
        11..=20 => "high",
        _ => "very_high",
    }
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
    let files = rg::files(&target, args.file_type.as_deref(), &extra_refs)?;
    let fallback_pattern = regex::Regex::new(
        r"^(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)|^(?:async\s+)?def\s+(\w+)\s*\(|^func\s+(?:\([^)]*\)\s+)?(\w+)\s*\(",
    )
    .expect("static fallback function-name regex literal");

    let mut results: Vec<FuncMetrics> = Vec::new();

    for f in &files {
        let Ok(content) = fs::read_to_string(f) else {
            continue;
        };
        let lines: Vec<&str> = content.lines().collect();
        if args.skip_generated && is_generated(&lines) {
            continue;
        }

        let syms = ts::symbols(f).unwrap_or_default();

        if !syms.is_empty() {
            // Tree-sitter path: accurate boundaries
            for sym in syms
                .iter()
                .filter(|s| matches!(s.kind.as_str(), "function" | "method" | "getter" | "setter"))
            {
                let s = (sym.start_line - 1).min(lines.len());
                let e = sym.end_line.min(lines.len());
                let body = lines[s..e].join("\n");
                let cyc = cyclomatic(&body);
                if cyc < args.min {
                    continue;
                }
                results.push(FuncMetrics {
                    path: sym.path.clone(),
                    name: sym.name.clone(),
                    kind: sym.kind.clone(),
                    start_line: sym.start_line,
                    end_line: sym.end_line,
                    loc: e.saturating_sub(s),
                    cyclomatic: cyc,
                    cognitive: cognitive(&body),
                });
            }
        } else {
            // rg fallback: regex-based function detection
            for (i, line) in lines.iter().enumerate() {
                let Some(cap) = fallback_pattern.captures(line.trim()) else {
                    continue;
                };
                let name = cap
                    .iter()
                    .skip(1)
                    .flatten()
                    .next()
                    .map(|m| m.as_str().to_owned())
                    .unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                let end = find_end_brace(&lines, i);
                let body = lines[i.min(lines.len())..end.min(lines.len())].join("\n");
                let cyc = cyclomatic(&body);
                if cyc < args.min {
                    continue;
                }
                results.push(FuncMetrics {
                    path: f.to_string_lossy().into_owned(),
                    name,
                    kind: "function".to_owned(),
                    start_line: i + 1,
                    end_line: end,
                    loc: end.saturating_sub(i),
                    cyclomatic: cyc,
                    cognitive: cognitive(&body),
                });
            }
        }
    }

    if args.sort {
        results.sort_by_key(|result| std::cmp::Reverse(result.cyclomatic));
    }

    let truncated = results.len() > args.limit;
    let count = results.len().min(args.limit);

    for m in results.iter().take(args.limit) {
        emit::emit(
            "complexity.fn",
            json!({
                "path":       m.path,
                "name":       m.name,
                "kind":       m.kind,
                "start_line": m.start_line,
                "end_line":   m.end_line,
                "loc":        m.loc,
                "cyclomatic": m.cyclomatic,
                "cognitive":  m.cognitive,
                "risk":       risk_label(m.cyclomatic),
            }),
        );
    }

    emit::meta(count, truncated, start);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_generated_markers() {
        assert!(is_generated(&[
            "// Code generated by protoc-gen-go. DO NOT EDIT.",
            "package x"
        ]));
        assert!(is_generated(&["// @generated", "fn main() {}"]));
        assert!(!is_generated(&["package x", "func f() {}"]));
    }
}
