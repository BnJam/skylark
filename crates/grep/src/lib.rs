use serde_json::json;
use skylark_core::{emit, rg};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Regex pattern to search
    pub pattern: String,
    /// Directories or files to search, repeatable (default: current directory)
    pub paths: Vec<PathBuf>,
    /// Filter by file type (e.g. rust, py, go)
    #[arg(long = "type")]
    pub file_type: Option<String>,
    /// Case-sensitive matching (default: case-insensitive)
    #[arg(long)]
    pub case_sensitive: bool,
    /// Maximum matches to return
    #[arg(long, default_value = "200")]
    pub limit: usize,
    /// Exclude files matching glob pattern (repeatable)
    #[arg(long)]
    pub exclude: Vec<String>,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let search_paths: Vec<PathBuf> = if args.paths.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        args.paths.clone()
    };

    // `rg` skips a missing path with a warning on stderr and still exits
    // successfully, which would let a partial search masquerade as a complete
    // one. Refuse up front instead: a caller must never read a smaller count
    // as a verified negative.
    let missing: Vec<String> = search_paths
        .iter()
        .filter(|p| !p.exists())
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if !missing.is_empty() {
        anyhow::bail!("no such path(s): {}", missing.join(", "));
    }

    let mut extra: Vec<String> = Vec::new();
    for e in &args.exclude {
        extra.push("--glob".to_owned());
        extra.push(format!("!{e}"));
    }
    let extra_refs: Vec<&str> = extra.iter().map(|s| s.as_str()).collect();

    let matches = rg::search_json_multi(
        &search_paths,
        &args.pattern,
        args.case_sensitive,
        args.file_type.as_deref(),
        &extra_refs,
    )?;

    let truncated = matches.len() > args.limit;
    let count = matches.len().min(args.limit);

    for m in matches.iter().take(args.limit) {
        emit::emit(
            "grep.match",
            json!({
                "path":  m.path.to_string_lossy(),
                "line":  m.line,
                "col":   m.col,
                "text":  m.text,
                "match": m.match_text,
            }),
        );
    }

    emit::meta(count, truncated, start);
    Ok(())
}
