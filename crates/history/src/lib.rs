use serde_json::json;
use skylark_core::{emit, git};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Optional file or directory to scope history
    pub path: Option<PathBuf>,
    #[arg(long, default_value = "30")]
    pub limit: usize,
    #[arg(long)]
    pub author: Option<String>,
    #[arg(long)]
    pub since: Option<String>,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let repo = std::env::current_dir()?;

    let commits = git::log(
        &repo,
        git::LogArgs {
            path: args.path.as_deref(),
            limit: Some(args.limit),
            author: args.author.as_deref(),
            since: args.since.as_deref(),
            name_only: false,
        },
    )?;

    let mut count = 0;
    let mut truncated = false;

    for commit in commits {
        if count >= args.limit {
            truncated = true;
            break;
        }

        emit::emit(
            "history.commit",
            json!({
                "hash": commit.hash,
                "timestamp": commit.timestamp,
                "author": commit.author,
                "subject": commit.message,
            }),
        );
        count += 1;
    }

    emit::meta(count, truncated, start);
    Ok(())
}
