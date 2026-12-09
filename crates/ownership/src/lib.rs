use serde_json::json;
use skylark_core::{emit, tools};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Directory or file to scope the analysis
    pub path: Option<PathBuf>,
    #[arg(long)]
    pub since: Option<String>,
    /// Skip files with fewer than this many total commits
    #[arg(long, default_value = "3")]
    pub min_commits: usize,
    #[arg(long, default_value = "200")]
    pub limit: usize,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let repo = std::env::current_dir()?;

    let ok = tools::command(tools::Tool::Git)
        .arg("-C")
        .arg(&repo)
        .args(["rev-parse", "--git-dir"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    anyhow::ensure!(ok, "Not a git repository");

    // git log --format=%H\t%ae --name-only
    let mut cmd = tools::command(tools::Tool::Git);
    cmd.arg("-C").arg(&repo);
    cmd.args([
        "log",
        "--format=%H\t%ae",
        "--name-only",
        "--diff-filter=ACDMRT",
    ]);
    if let Some(since) = &args.since {
        cmd.arg(format!("--since={since}"));
    }
    if let Some(path) = &args.path {
        cmd.arg("--").arg(path);
    }

    let out = cmd.output()?;
    anyhow::ensure!(out.status.success(), "git log failed");

    // Parse: blocks separated by blank lines.
    // First line of block: "<hash>\t<email>", then file paths (one per line).
    let text = String::from_utf8_lossy(&out.stdout);
    // file → author_email → commit_count
    let mut file_authors: HashMap<String, HashMap<String, usize>> = HashMap::new();

    let mut current_author: Option<String> = None;
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        if let Some(tab) = line.find('\t') {
            // Header line: "<hash>\t<email>"
            current_author = Some(line[tab + 1..].trim().to_owned());
        } else if let Some(ref author) = current_author {
            // git log already scoped output via `-- <path>`; paths are always repo-relative
            *file_authors
                .entry(line.to_owned())
                .or_default()
                .entry(author.clone())
                .or_insert(0) += 1;
        }
    }

    let mut records: Vec<OwnershipRecord> = file_authors
        .into_iter()
        .filter_map(|(path, authors)| build_record(path, authors, args.min_commits))
        .collect();

    records.sort_by(|a, b| {
        b.gini
            .partial_cmp(&a.gini)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let truncated = records.len() > args.limit;
    let count = records.len().min(args.limit);

    for rec in records.iter().take(args.limit) {
        emit::emit(
            "ownership.file",
            json!({
                "path":           rec.path,
                "gini":           rec.gini,
                "author_count":   rec.author_count,
                "top_author":     rec.top_author,
                "top_author_pct": rec.top_author_pct,
                "total_commits":  rec.total_commits,
            }),
        );
    }

    emit::meta(count, truncated, start);
    Ok(())
}

struct OwnershipRecord {
    path: String,
    gini: f64,
    author_count: usize,
    top_author: String,
    top_author_pct: f64,
    total_commits: usize,
}

fn build_record(
    path: String,
    authors: HashMap<String, usize>,
    min_commits: usize,
) -> Option<OwnershipRecord> {
    let total: usize = authors.values().sum();
    if total < min_commits {
        return None;
    }

    let mut counts: Vec<(&String, usize)> = authors.iter().map(|(k, &v)| (k, v)).collect();
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));

    let (top_author, top_count) = counts[0];
    let top_author_pct = top_count as f64 / total as f64;
    let n = counts.len();

    // Gini: G = Σ_{i,j} |xi - xj| / (2 * n² * x̄)
    let gini = if n <= 1 {
        1.0
    } else {
        let xs: Vec<f64> = counts.iter().map(|(_, c)| *c as f64).collect();
        let mean = xs.iter().sum::<f64>() / n as f64;
        if mean == 0.0 {
            0.0
        } else {
            let sum_abs_diff: f64 = xs
                .iter()
                .flat_map(|&xi| xs.iter().map(move |&xj| (xi - xj).abs()))
                .sum();
            sum_abs_diff / (2.0 * n as f64 * n as f64 * mean)
        }
    };

    Some(OwnershipRecord {
        path,
        gini,
        author_count: n,
        top_author: top_author.clone(),
        top_author_pct,
        total_commits: total,
    })
}
