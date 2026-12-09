use serde_json::json;
use skylark_core::{emit, tools, ts, utils};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Base ref to compare against (default: HEAD)
    pub base_ref: Option<String>,
    /// Only report symbols where complexity worsened by at least N
    #[arg(long)]
    pub min_complexity_delta: Option<i64>,
    /// Restrict to one language extension
    #[arg(long = "type")]
    pub file_type: Option<String>,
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

    let base_ref = args.base_ref.as_deref().unwrap_or("HEAD");

    let changed = changed_files(&repo, base_ref)?;
    if changed.is_empty() {
        emit::meta(0, false, start);
        return Ok(());
    }

    let file_type = args.file_type.as_deref();
    let min_delta = args.min_complexity_delta;
    let mut count = 0usize;
    for path in &changed {
        if !passes_filter(path, file_type) {
            continue;
        }

        let old_syms = symbols_at_ref(&repo, base_ref, path);
        let new_syms = symbols_at_worktree(path);
        let old_map = index_by_name(&old_syms);
        let new_map = index_by_name(&new_syms);

        let records = diff_records(path, &repo, base_ref, &old_map, &new_map, min_delta);
        for (event, payload) in records {
            emit::emit(event, payload);
            count += 1;
        }
    }

    emit::meta(count, false, start);
    Ok(())
}

/// Keep a file only if it matches the user-provided `file_type` filter (if any)
/// and is one of the tree-sitter-supported extensions.
fn passes_filter(path: &str, file_type: Option<&str>) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    if let Some(ft) = file_type {
        if ext != ft {
            return false;
        }
    }
    matches!(ext, "rs" | "go" | "py" | "ts" | "js" | "tsx")
}

/// Index a symbol slice by name for O(1) set-difference lookups.
fn index_by_name(syms: &[ts::TsSymbol]) -> HashMap<&str, &ts::TsSymbol> {
    syms.iter().map(|s| (s.name.as_str(), s)).collect()
}

/// Build the `diff.added` / `diff.removed` / `diff.modified` event records for one file.
fn diff_records(
    path: &str,
    repo: &Path,
    base_ref: &str,
    old_map: &HashMap<&str, &ts::TsSymbol>,
    new_map: &HashMap<&str, &ts::TsSymbol>,
    min_complexity_delta: Option<i64>,
) -> Vec<(&'static str, serde_json::Value)> {
    let mut recs: Vec<(&'static str, serde_json::Value)> = Vec::new();

    recs.extend(added_records(path, new_map, old_map));
    recs.extend(removed_records(path, old_map, new_map));
    recs.extend(modified_records(
        path,
        repo,
        base_ref,
        new_map,
        old_map,
        min_complexity_delta,
    ));
    recs
}

fn added_records<'a>(
    path: &str,
    new_map: &HashMap<&'a str, &'a ts::TsSymbol>,
    old_map: &HashMap<&str, &ts::TsSymbol>,
) -> Vec<(&'static str, serde_json::Value)> {
    let mut recs = Vec::new();
    for (name, sym) in new_map {
        if old_map.contains_key(name) {
            continue;
        }
        let body = read_lines(path, sym.start_line, sym.end_line);
        recs.push((
            "diff.added",
            json!({
                "path":       path,
                "name":       name,
                "kind":       sym.kind,
                "start_line": sym.start_line,
                "complexity": cyclomatic(&body),
            }),
        ));
    }
    recs
}

fn removed_records<'a>(
    path: &str,
    old_map: &HashMap<&'a str, &'a ts::TsSymbol>,
    new_map: &HashMap<&str, &ts::TsSymbol>,
) -> Vec<(&'static str, serde_json::Value)> {
    let mut recs = Vec::new();
    for (name, sym) in old_map {
        if new_map.contains_key(name) {
            continue;
        }
        recs.push((
            "diff.removed",
            json!({
                "path": path,
                "name": name,
                "kind": sym.kind,
            }),
        ));
    }
    recs
}

fn modified_records<'a>(
    path: &str,
    repo: &Path,
    base_ref: &str,
    new_map: &HashMap<&'a str, &'a ts::TsSymbol>,
    old_map: &HashMap<&str, &ts::TsSymbol>,
    min_complexity_delta: Option<i64>,
) -> Vec<(&'static str, serde_json::Value)> {
    let mut recs = Vec::new();
    for (name, new_sym) in new_map {
        let Some(old_sym) = old_map.get(name) else {
            continue;
        };
        let old_body = body_at_ref(repo, base_ref, path, old_sym.start_line, old_sym.end_line);
        let new_body = read_lines(path, new_sym.start_line, new_sym.end_line);
        // Skip if bodies are identical (rename/reorder without content change).
        if old_body.trim() == new_body.trim() {
            continue;
        }
        let complexity_before = cyclomatic(&old_body) as i64;
        let complexity_after = cyclomatic(&new_body) as i64;
        let complexity_delta = complexity_after - complexity_before;
        if let Some(min) = min_complexity_delta {
            if complexity_delta < min {
                continue;
            }
        }
        recs.push((
            "diff.modified",
            json!({
                "path":               path,
                "name":               name,
                "kind":               new_sym.kind,
                "start_line":         new_sym.start_line,
                "complexity_before":  complexity_before,
                "complexity_after":   complexity_after,
                "complexity_delta":   complexity_delta,
            }),
        ));
    }
    recs
}

fn changed_files(repo: &Path, base_ref: &str) -> anyhow::Result<Vec<String>> {
    // Compare working tree against base_ref using diff --name-only.
    // If base_ref == "HEAD", compare against HEAD (staged + unstaged changes).
    let out = tools::command(tools::Tool::Git)
        .arg("-C")
        .arg(repo)
        .args(["diff", "--name-only", base_ref])
        .output()?;

    let mut files: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| l.to_owned())
        .collect();

    // Also include staged changes not yet in working tree diff.
    let staged = tools::command(tools::Tool::Git)
        .arg("-C")
        .arg(repo)
        .args(["diff", "--name-only", "--cached", base_ref])
        .output()?;

    for line in String::from_utf8_lossy(&staged.stdout).lines() {
        if !line.is_empty() && !files.contains(&line.to_owned()) {
            files.push(line.to_owned());
        }
    }

    Ok(files)
}

fn symbols_at_ref(repo: &Path, git_ref: &str, path: &str) -> Vec<ts::TsSymbol> {
    // Write `git show <ref>:<path>` to a temp file, parse with ts::symbols.
    let out = tools::command(tools::Tool::Git)
        .arg("-C")
        .arg(repo)
        .args(["show", &format!("{git_ref}:{path}")])
        .output()
        .ok();

    let content = match out {
        Some(o) if o.status.success() => o.stdout,
        _ => return vec![],
    };

    with_temp_file(path, &content, |tmp| ts::symbols(tmp).unwrap_or_default())
}

fn symbols_at_worktree(path: &str) -> Vec<ts::TsSymbol> {
    ts::symbols(Path::new(path)).unwrap_or_default()
}

fn body_at_ref(repo: &Path, git_ref: &str, path: &str, start: usize, end: usize) -> String {
    let out = tools::command(tools::Tool::Git)
        .arg("-C")
        .arg(repo)
        .args(["show", &format!("{git_ref}:{path}")])
        .output()
        .ok();
    let content = match out {
        Some(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
        _ => return String::new(),
    };
    extract_lines(&content, start, end)
}

fn read_lines(path: &str, start: usize, end: usize) -> String {
    let content = std::fs::read_to_string(path).unwrap_or_default();
    extract_lines(&content, start, end)
}

fn extract_lines(content: &str, start: usize, end: usize) -> String {
    content
        .lines()
        .enumerate()
        .filter(|(i, _)| *i + 1 >= start && *i < end)
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join("\n")
}

fn cyclomatic(body: &str) -> usize {
    1 + utils::branch_re().find_iter(body).count()
}

/// Write `content` to a temp file with the same extension as `path`, call `f`, delete the file.
fn with_temp_file<F, R>(path: &str, content: &[u8], f: F) -> R
where
    F: FnOnce(&Path) -> R,
{
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("tmp");
    let tmp_path =
        std::env::temp_dir().join(format!("skylark-diff-{}.{}", std::process::id(), ext));
    if let Ok(mut file) = std::fs::File::create(&tmp_path) {
        let _ = file.write_all(content);
    }
    let result = f(&tmp_path);
    let _ = std::fs::remove_file(&tmp_path);
    result
}
