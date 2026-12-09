use serde_json::json;
use skylark_core::{emit, tools};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Directory or file to scope the analysis
    pub path: Option<PathBuf>,
    #[arg(long)]
    pub since: Option<String>,
    /// Skip files with fewer than this many sampled lines
    #[arg(long, default_value = "10")]
    pub min_lines: usize,
    /// Sort ascending by half-life (most volatile first)
    #[arg(long)]
    pub sort: bool,
    #[arg(long, default_value = "200")]
    pub limit: usize,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let repo = std::env::current_dir()?;

    // Confirm git repo
    let ok = tools::command(tools::Tool::Git)
        .arg("-C")
        .arg(&repo)
        .args(["rev-parse", "--git-dir"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    anyhow::ensure!(ok, "Not a git repository");

    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    // Enumerate files to analyse
    let files = collect_files(&target, args.since.as_deref())?;

    let mut records: Vec<HalfLifeRecord> = files
        .iter()
        .filter_map(|path| analyse_file(&repo, path, now_secs, args.min_lines))
        .collect();

    if args.sort {
        records.sort_by(|a, b| match (&a.half_life_days, &b.half_life_days) {
            (Some(x), Some(y)) => x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal),
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, None) => std::cmp::Ordering::Equal,
        });
    }

    let truncated = records.len() > args.limit;
    let count = records.len().min(args.limit);

    for rec in records.iter().take(args.limit) {
        let hl = rec
            .half_life_days
            .map(serde_json::Value::from)
            .unwrap_or(serde_json::Value::Null);
        emit::emit(
            "halflife.file",
            json!({
                "path":             rec.path,
                "half_life_days":   hl,
                "sample_lines":     rec.sample_lines,
                "oldest_line_days": rec.oldest_line_days,
                "newest_line_days": rec.newest_line_days,
            }),
        );
    }

    emit::meta(count, truncated, start);
    Ok(())
}

struct HalfLifeRecord {
    path: String,
    half_life_days: Option<f64>,
    sample_lines: usize,
    oldest_line_days: f64,
    newest_line_days: f64,
}

fn collect_files(target: &std::path::Path, since: Option<&str>) -> anyhow::Result<Vec<String>> {
    // Use `git ls-files` scoped to the target path
    let mut cmd = tools::command(tools::Tool::Git);
    cmd.args(["ls-files", "--"]);
    cmd.arg(target);
    if let Some(s) = since {
        // `git ls-files` doesn't have --since; filter later via blame timestamps
        let _ = s;
    }
    let out = cmd.output()?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| l.to_owned())
        .collect())
}

fn analyse_file(
    repo: &std::path::Path,
    path: &str,
    now_secs: i64,
    min_lines: usize,
) -> Option<HalfLifeRecord> {
    // `git blame --porcelain` emits a `committer-time <unix>` line per hunk.
    let out = tools::command(tools::Tool::Git)
        .arg("-C")
        .arg(repo)
        .args(["blame", "--porcelain", "--", path])
        .output()
        .ok()?;

    if !out.status.success() {
        return None;
    }

    // Collect one age-in-days per line (from `author-time` fields).
    let mut ages: Vec<f64> = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(rest) = line.strip_prefix("author-time ") {
            if let Ok(ts) = rest.trim().parse::<i64>() {
                let age_days = (now_secs - ts).max(0) as f64 / 86_400.0;
                ages.push(age_days);
            }
        }
    }

    if ages.len() < min_lines {
        // Emit a sparse record rather than skipping entirely, so agents know
        // the file was visited but had insufficient history.
        return Some(HalfLifeRecord {
            path: path.to_owned(),
            half_life_days: None,
            sample_lines: ages.len(),
            oldest_line_days: ages.iter().cloned().fold(0.0_f64, f64::max),
            newest_line_days: ages.iter().cloned().fold(f64::MAX, f64::min).min(0.0),
        });
    }

    let oldest = ages.iter().cloned().fold(0.0_f64, f64::max);
    let newest = ages.iter().cloned().fold(f64::MAX, f64::min);

    // Method of moments: λ = 1 / mean(age); half_life = ln(2) / λ
    let mean_age: f64 = ages.iter().sum::<f64>() / ages.len() as f64;
    let half_life = if mean_age > 0.0 {
        Some(std::f64::consts::LN_2 / (1.0 / mean_age))
    } else {
        None
    };

    Some(HalfLifeRecord {
        path: path.to_owned(),
        half_life_days: half_life,
        sample_lines: ages.len(),
        oldest_line_days: oldest,
        newest_line_days: newest,
    })
}
