use fuzzy_matcher::skim::SkimMatcherV2;
use fuzzy_matcher::FuzzyMatcher;
use serde_json::json;
use skylark_core::{emit, rg};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Query string (path substring, content regex, or fuzzy line query depending on mode)
    pub query: String,
    /// Search file content instead of file paths
    #[arg(long)]
    pub content: bool,
    /// Filter by file type (e.g. rust, py, go)
    #[arg(long = "type")]
    pub file_type: Option<String>,
    /// Maximum results to return
    #[arg(long, default_value = "50")]
    pub limit: usize,
    /// Case-sensitive matching (default: case-insensitive)
    #[arg(long)]
    pub case_sensitive: bool,
    /// Exclude files matching glob pattern (repeatable)
    #[arg(long)]
    pub exclude: Vec<String>,
    /// Fuzzy match file paths with relevance scoring (file-name mode only)
    #[arg(long, conflicts_with = "content")]
    pub fuzzy: bool,
    /// Fuzzy match content lines with relevance scoring (requires --content)
    #[arg(long, requires = "content", conflicts_with = "fuzzy")]
    pub fuzzy_lines: bool,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let search_path = PathBuf::from(".");

    let mut extra: Vec<String> = Vec::new();
    for e in &args.exclude {
        extra.push("--glob".to_owned());
        extra.push(format!("!{e}"));
    }
    let extra_refs: Vec<&str> = extra.iter().map(|s| s.as_str()).collect();

    if args.fuzzy_lines {
        // Ripgrep provides file filtering, ignore handling, and stable source locations;
        // fuzzy matching is then applied to each non-empty line it returns.
        let lines = rg::search_json(
            &search_path,
            ".",
            true,
            args.file_type.as_deref(),
            &extra_refs,
        )?;
        let matcher = SkimMatcherV2::default().smart_case();

        let mut scored: Vec<_> = lines
            .into_iter()
            .filter_map(|line| {
                matcher
                    .fuzzy_match(&line.text, &args.query)
                    .map(|score| (line, score))
            })
            .collect();

        scored.sort_unstable_by(|(a, a_score), (b, b_score)| {
            b_score
                .cmp(a_score)
                .then_with(|| a.path.cmp(&b.path))
                .then_with(|| a.line.cmp(&b.line))
        });

        let truncated = scored.len() > args.limit;
        let count = scored.len().min(args.limit);

        for (line, score) in scored.iter().take(args.limit) {
            emit::emit(
                "search.match",
                json!({
                    "path":  line.path.to_string_lossy(),
                    "line":  line.line,
                    "text":  line.text,
                    "score": score,
                }),
            );
        }

        emit::meta(count, truncated, start);
    } else if args.content {
        let matches = rg::search_json(
            &search_path,
            &args.query,
            args.case_sensitive,
            args.file_type.as_deref(),
            &extra_refs,
        )?;

        let truncated = matches.len() > args.limit;
        let count = matches.len().min(args.limit);

        for m in matches.iter().take(args.limit) {
            emit::emit(
                "search.match",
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
    } else if args.fuzzy {
        let all_files = rg::files(&search_path, args.file_type.as_deref(), &extra_refs)?;
        let matcher = SkimMatcherV2::default().smart_case();

        let mut scored: Vec<(String, i64)> = Vec::new();
        for p in &all_files {
            let path_str = p.to_string_lossy().to_string();
            let filename = p
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();

            let path_score = matcher.fuzzy_match(&path_str, &args.query);
            let name_score = matcher.fuzzy_match(&filename, &args.query);

            let score = match (path_score, name_score) {
                (Some(p), Some(n)) => p + n,
                (Some(p), None) => p,
                (None, Some(n)) => n,
                (None, None) => continue,
            };

            scored.push((path_str, score));
        }

        scored.sort_unstable_by_key(|b| std::cmp::Reverse(b.1));

        let truncated = scored.len() > args.limit;
        let count = scored.len().min(args.limit);

        for (path, score) in scored.iter().take(args.limit) {
            emit::emit("search.file", json!({ "path": path, "score": score }));
        }

        emit::meta(count, truncated, start);
    } else {
        let all_files = rg::files(&search_path, args.file_type.as_deref(), &extra_refs)?;
        let query_lower = args.query.to_lowercase();

        let mut count = 0;
        let mut truncated = false;

        for p in &all_files {
            let path_str = p.to_string_lossy();
            let hit = if args.case_sensitive {
                path_str.contains(args.query.as_str())
            } else {
                path_str.to_lowercase().contains(&query_lower)
            };
            if !hit {
                continue;
            }
            if count >= args.limit {
                truncated = true;
                break;
            }
            emit::emit("search.file", json!({ "path": path_str }));
            count += 1;
        }

        emit::meta(count, truncated, start);
    }

    Ok(())
}
