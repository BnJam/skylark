mod blame;
mod collect;
mod output;
mod record;

use skylark_core::{emit, tools, ts};
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Directory or file to analyse (default: current directory)
    pub path: Option<PathBuf>,
    /// Restrict to one language extension (rs, go, py, ts, js)
    #[arg(long = "type")]
    pub file_type: Option<String>,
    /// Sort by commit_count descending (most churned first)
    #[arg(long)]
    pub sort: bool,
    /// Skip functions with fewer than N commits touching their lines
    #[arg(long, default_value = "1")]
    pub min_commits: usize,
    /// Scope git history to commits since this date (e.g. 6-months-ago)
    #[arg(long)]
    pub since: Option<String>,
    #[arg(long, default_value = "200")]
    pub limit: usize,
    /// Include files normally excluded by ignore rules (.gitignore, build output dirs)
    #[arg(long)]
    pub no_ignore: bool,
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
    anyhow::ensure!(ok, "not a git repository");

    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    let extra: &[&str] = if args.no_ignore {
        &["--no-ignore"]
    } else {
        &[]
    };
    let files = collect::collect_source_files(&target, args.file_type.as_deref(), extra);
    if files.is_empty() {
        emit::meta(0, false, start);
        return Ok(());
    }

    let mut records = Vec::new();

    for file in &files {
        let syms = match ts::symbols(file) {
            Ok(s) if !s.is_empty() => s,
            _ => continue,
        };

        let blame_output = match blame::run_blame(&repo, file, args.since.as_deref()) {
            Some(b) => b,
            None => continue,
        };

        let line_data = blame::parse_blame(&blame_output, now_secs);
        if line_data.is_empty() {
            continue;
        }

        let file_str = file.to_string_lossy().into_owned();
        for sym in &syms {
            if let Some(r) =
                record::compute_fn_metrics(sym, &line_data, &file_str, args.min_commits)
            {
                records.push(r);
            }
        }
    }

    if args.sort {
        records.sort_by_key(|record| std::cmp::Reverse(record.commit_count));
    }

    let truncated = records.len() > args.limit;
    let count = records.len().min(args.limit);

    for r in records.iter().take(args.limit) {
        output::emit_churn_record(r);
    }

    emit::meta(count, truncated, start);
    Ok(())
}
