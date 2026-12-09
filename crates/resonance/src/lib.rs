use serde_json::json;
use skylark_core::{emit, git};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Directory or file to scope the analysis
    pub path: Option<PathBuf>,
    #[arg(long)]
    pub since: Option<String>,
    /// Minimum Jaccard score to emit (0.0–1.0)
    #[arg(long, default_value = "0.10")]
    pub min_score: f64,
    /// Minimum co-change count
    #[arg(long, default_value = "3")]
    pub min_count: usize,
    /// Skip commits touching more than this many files (mass-refactor noise)
    #[arg(long, default_value = "20")]
    pub max_files: usize,
    #[arg(long, default_value = "100")]
    pub limit: usize,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let repo = std::env::current_dir()?;

    let (_, _, ok) = git::run_raw(&repo, &["rev-parse", "--git-dir"])?;
    anyhow::ensure!(ok, "Not a git repository");

    let commits = git::log(
        &repo,
        git::LogArgs {
            path: args.path.as_deref(),
            limit: None,
            author: None,
            since: args.since.as_deref(),
            name_only: true,
        },
    )?;

    let mut file_commits: HashMap<String, usize> = HashMap::new();
    let mut pair_commits: HashMap<(String, String), usize> = HashMap::new();

    for commit in &commits {
        if commit.files.len() > args.max_files {
            continue;
        }

        let files: Vec<String> = commit
            .files
            .iter()
            .map(|f| f.to_string_lossy().into_owned())
            .collect();

        for f in &files {
            *file_commits.entry(f.clone()).or_insert(0) += 1;
        }

        for i in 0..files.len() {
            for j in (i + 1)..files.len() {
                let key = if files[i] <= files[j] {
                    (files[i].clone(), files[j].clone())
                } else {
                    (files[j].clone(), files[i].clone())
                };
                *pair_commits.entry(key).or_insert(0) += 1;
            }
        }
    }

    // Jaccard similarity: co / (a + b - co)
    let mut results: Vec<(f64, String, String, usize, usize, usize)> = pair_commits
        .into_iter()
        .filter_map(|((fa, fb), co)| {
            if co < args.min_count {
                return None;
            }
            let ca = *file_commits.get(&fa).unwrap_or(&0);
            let cb = *file_commits.get(&fb).unwrap_or(&0);
            let union = ca + cb - co;
            if union == 0 {
                return None;
            }
            let score = co as f64 / union as f64;
            if score < args.min_score {
                return None;
            }
            Some((score, fa, fb, co, ca, cb))
        })
        .collect();

    results.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    let truncated = results.len() > args.limit;
    let count = results.len().min(args.limit);

    for (score, fa, fb, co, ca, cb) in results.iter().take(args.limit) {
        let deleted_a = !repo.join(fa).exists();
        let deleted_b = !repo.join(fb).exists();
        emit::emit(
            "resonance.pair",
            json!({
                "file_a":      fa,
                "file_b":      fb,
                "co_changes":  co,
                "changes_a":   ca,
                "changes_b":   cb,
                "score":       score,
                "deleted_a":   deleted_a,
                "deleted_b":   deleted_b,
            }),
        );
    }

    emit::meta(count, truncated, start);
    Ok(())
}
