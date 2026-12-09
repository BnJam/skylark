use serde_json::json;
use skylark_core::{emit, git};
use std::collections::HashSet;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Show diff stat summary
    #[arg(long)]
    pub diff: bool,
    /// Show only staged changes
    #[arg(long)]
    pub staged: bool,
    /// Maximum files to return
    #[arg(long, default_value = "200")]
    pub limit: usize,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let repo = std::env::current_dir()?;

    let (_, _, ok) = git::run_raw(&repo, &["rev-parse", "--git-dir"])?;
    anyhow::ensure!(ok, "Not a git repository");

    let mut status_args = vec!["status", "--porcelain"];
    if args.staged {
        status_args.push("--staged");
    }
    let output = git::run(&repo, &status_args)?;

    let entries = parse_porcelain_entries(&output);
    let conflicted = find_conflicts(&entries, args.staged);

    let truncated = entries.len() > args.limit;
    let count = entries.len().min(args.limit);
    for entry in entries.iter().take(args.limit) {
        emit::emit(
            "changed.file",
            json!({
                "path":     entry.path,
                "staged":   entry.staged,
                "worktree": entry.worktree,
            }),
        );
        if conflicted.contains(&entry.path) {
            emit::emit("changed.conflict", json!({ "path": entry.path }));
        }
    }

    if args.diff {
        emit_diff_stat_summary(&repo)?;
    }

    emit::meta(count, truncated, start);
    Ok(())
}

struct Entry {
    path: String,
    staged: String,
    worktree: String,
}

/// Parse `git status --porcelain` output into typed entries.
fn parse_porcelain_entries(output: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    for line in output.lines() {
        if line.is_empty() || line.len() < 3 {
            continue;
        }
        entries.push(Entry {
            staged: line[0..1].to_owned(),
            worktree: line[1..2].to_owned(),
            path: line[3..].trim_end().to_owned(),
        });
    }
    entries
}

/// Working-tree-modified files containing `<<<<<<<` conflict markers.
/// Staged-only mode skips scanning because such files were never written to disk.
fn find_conflicts(entries: &[Entry], staged_only: bool) -> HashSet<String> {
    if staged_only {
        return HashSet::new();
    }
    entries
        .iter()
        .filter(|e| e.worktree != " " && e.worktree != "?")
        .filter(|e| has_conflict_marker(&e.path))
        .map(|e| e.path.clone())
        .collect()
}

/// Emit the trailing `git diff --stat HEAD` summary line as a `changed.stat` record.
fn emit_diff_stat_summary(repo: &std::path::Path) -> anyhow::Result<()> {
    let stat_out = git::run(repo, &["diff", "--stat", "HEAD"])?;
    if let Some(last) = stat_out.lines().last() {
        let last = last.trim();
        if !last.is_empty() {
            emit::emit("changed.stat", json!({ "summary": last }));
        }
    }
    Ok(())
}

fn has_conflict_marker(path: &str) -> bool {
    std::fs::read_to_string(path)
        .map(|content| content.lines().any(|line| line.starts_with("<<<<<<<")))
        .unwrap_or(false)
}
