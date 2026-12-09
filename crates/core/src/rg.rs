use crate::{emit, error::Error, error::RG_FIX_HINT, tools, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use tools::Tool;

fn debug_args(cmd: &Command) -> Vec<String> {
    std::iter::once(cmd.get_program().to_string_lossy().into_owned())
        .chain(cmd.get_args().map(|a| a.to_string_lossy().into_owned()))
        .collect()
}

/// A single match from `rg --json` output.
#[derive(Debug)]
pub struct RgMatch {
    pub path: PathBuf,
    pub line: u64,
    pub col: u64,
    pub text: String,
    pub match_text: Option<String>,
}

#[derive(Deserialize)]
struct RgLine {
    #[serde(rename = "type")]
    kind: String,
    data: RgData,
}

#[derive(Deserialize)]
struct RgData {
    path: Option<RgValue>,
    lines: Option<RgValue>,
    line_number: Option<u64>,
    submatches: Option<Vec<RgSubmatch>>,
}

#[derive(Deserialize)]
struct RgValue {
    text: String,
}

#[derive(Deserialize)]
struct RgSubmatch {
    #[serde(rename = "match")]
    match_: RgValue,
    start: u64,
}

/// Convenience error for an `rg` spawn failure: a friendly "not found"
/// diagnostic when the binary is missing, the raw I/O error otherwise.
fn spawn_output(cmd: &mut Command) -> Result<std::process::Output> {
    cmd.output().map_err(|e| Error::io_spawn_context(&e, "rg"))
}

/// List all files under `path`, optionally filtered by `type_` and `extra_args`.
///
/// Uses `rg --files`; when ripgrep is not installed and no extra `rg`-specific
/// arguments are needed, falls back to a built-in directory walk so that
/// tree-sitter-based commands (deadcode, complexity, outline, …) keep working
/// on machines without ripgrep.
pub fn files(path: &Path, type_: Option<&str>, extra_args: &[&str]) -> Result<Vec<PathBuf>> {
    if tools::available(Tool::Ripgrep).is_none() {
        if !extra_args.is_empty() {
            return Err(Error::RipgrepMissing {
                hint: format!(
                    "{RG_FIX_HINT} (extra rg arguments {extra_args:?} need real ripgrep)"
                ),
            });
        }
        emit::warn("ripgrep (rg) not found — falling back to the built-in directory walk (fewer ignore rules honoured); install ripgrep or set SKYLARK_RG for faster, more accurate enumeration");
        return walk_files(path, type_);
    }
    files_via_rg(path, type_, extra_args)
}

fn files_via_rg(path: &Path, type_: Option<&str>, extra_args: &[&str]) -> Result<Vec<PathBuf>> {
    let mut cmd = tools::command(tools::Tool::Ripgrep);
    // Honour .gitignore even outside a git repository (rg's default is to
    // apply .gitignore rules only inside one).
    cmd.arg("--no-require-git");
    cmd.arg("--files");
    if let Some(t) = type_ {
        cmd.args(type_args(t));
    }
    for a in extra_args {
        cmd.arg(a);
    }
    if path != std::path::Path::new(".") {
        cmd.arg(path);
    }
    let dbg = debug_args(&cmd);
    emit::debug_cmd("rg", &dbg, None);
    let out = spawn_output(&mut cmd)?;
    emit::debug_cmd("rg", &dbg, out.status.code());
    warn_rg_error(&out);
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect())
}

/// Directories the fallback walker never descends into (mirrors rg's defaults
/// plus common build/vendor output).
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "__pycache__",
    ".venv",
    "venv",
    "coverage",
    ".next",
];

/// rg args selecting `--type t`; `t` also matches `*.t`, so bare extensions
/// (`tsx`, `rs`) work alongside rg type names (`ts`, `rust`).
fn type_args(t: &str) -> Vec<String> {
    if t == "all" {
        return vec!["--type".into(), t.into()];
    }
    vec![
        "--type-add".into(),
        format!("{t}:*.{t}"),
        "--type".into(),
        t.into(),
    ]
}

/// Surface rg's stderr on exit 2 (error) as a warning. "No files were
/// searched" (a type with no matching files) is an empty result, not an error.
fn warn_rg_error(out: &std::process::Output) {
    if out.status.code() != Some(2) {
        return;
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("No files were searched") {
        return;
    }
    if let Some(line) = stderr.lines().find(|l| !l.trim().is_empty()) {
        emit::warn(line.trim());
    }
}

/// Map an rg `--type` name onto the extensions skylark's fallback walker can
/// filter on. Unknown types yield an empty slice.
fn extensions_for_type(type_: &str) -> &'static [&'static str] {
    match type_ {
        "rust" => &["rs"],
        "py" => &["py", "pyi"],
        "go" => &["go"],
        "ts" => &["ts", "tsx", "mts", "cts"],
        "js" => &["js", "jsx", "mjs", "cjs"],
        "sh" => &["sh", "bash", "zsh"],
        "c" => &["c", "h"],
        "cpp" => &["cpp", "cc", "cxx", "hpp", "hh"],
        "java" => &["java"],
        "ruby" => &["rb"],
        "swift" => &["swift"],
        _ => &[],
    }
}

/// Deterministic recursive directory walk used when ripgrep is unavailable.
/// Skips hidden directories, `SKIP_DIRS`, and honours the `--type` extension
/// filter; an unmapped type is treated as a bare extension.
fn walk_files(path: &Path, type_: Option<&str>) -> Result<Vec<PathBuf>> {
    let exts: Vec<&str> = match type_ {
        Some(t) if extensions_for_type(t).is_empty() => vec![t],
        Some(t) => extensions_for_type(t).to_vec(),
        None => Vec::new(),
    };
    walk_files_by_exts(path, &exts)
}

fn walk_files_by_exts(path: &Path, exts: &[&str]) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    walk_dir(path, exts, &mut out);
    out.sort();
    Ok(out)
}

/// Filter out paths that live under one of skylark's well-known build/vendor
/// directories. Applied to `rg --files` output, which (unlike the fallback
/// walker) does not skip those directories when they are not gitignored.
fn has_skip_component(p: &Path) -> bool {
    p.components().any(|c| {
        c.as_os_str()
            .to_str()
            .is_some_and(|s| SKIP_DIRS.contains(&s))
    })
}

/// List all files under `path` whose extension is in `exts` (no dot), honouring
/// ignore rules (`.gitignore`, `.ignore`).
///
/// Uses `rg --files` when available; otherwise falls back to the built-in
/// directory walk. Unlike [`files`], callers can pass an arbitrary extension
/// list that has no `rg` `--type` equivalent, so all collectors can share one
/// discovery path.
///
/// When `extra_args` does not opt out of ignore handling (no `--no-ignore`),
/// results are additionally filtered against skylark's `SKIP_DIRS` so build
/// output directories are excluded even when they are not gitignored.
pub fn files_with_exts(path: &Path, exts: &[&str], extra_args: &[&str]) -> Result<Vec<PathBuf>> {
    let skip_filter = !extra_args.contains(&"--no-ignore");
    let listed = if tools::available(Tool::Ripgrep).is_none() {
        if !extra_args.is_empty() {
            return Err(Error::RipgrepMissing {
                hint: format!(
                    "{RG_FIX_HINT} (extra rg arguments {extra_args:?} need real ripgrep)"
                ),
            });
        }
        emit::warn("ripgrep (rg) not found — falling back to the built-in directory walk (fewer ignore rules honoured); install ripgrep or set SKYLARK_RG for faster, more accurate enumeration");
        walk_files_by_exts(path, exts)?
    } else {
        files_via_rg(path, None, extra_args)?
    };
    let mut out: Vec<PathBuf> = listed
        .into_iter()
        .filter(|f| {
            f.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| exts.contains(&e))
        })
        .filter(|f| !skip_filter || !has_skip_component(f))
        .collect();
    out.sort();
    out.dedup();
    Ok(out)
}

fn walk_dir(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return; // unreadable directory: skip silently, like rg does
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let p = entry.path();
        if ft.is_dir() {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                let skip = name.starts_with('.') || SKIP_DIRS.contains(&name);
                if !skip {
                    walk_dir(&p, exts, out);
                }
            }
            continue;
        }
        if !ft.is_file() {
            continue;
        }
        // Report repo-relative paths like rg does.
        let rel = p.strip_prefix(".").unwrap_or(&p).to_path_buf();
        if !exts.is_empty() {
            let matches = rel
                .extension()
                .and_then(|e| e.to_str())
                .map(|ext| exts.contains(&ext))
                .unwrap_or(false);
            if !matches {
                continue;
            }
        }
        out.push(rel);
    }
}

/// Run `rg --json` over a single path and return structured match results.
pub fn search_json(
    path: &Path,
    pattern: &str,
    case_sensitive: bool,
    type_: Option<&str>,
    extra_args: &[&str],
) -> Result<Vec<RgMatch>> {
    search_json_multi(&[path], pattern, case_sensitive, type_, extra_args)
}

/// Run `rg --json` over one or more search roots and return structured match
/// results.
///
/// `rg` accepts multiple paths natively, so this is a single process
/// invocation: the caller gets one result set and therefore an accurate
/// aggregate count. An empty slice — or a lone `.` — searches the current
/// directory, which keeps `rg`'s output paths relative to the CWD.
pub fn search_json_multi<P: AsRef<Path>>(
    paths: &[P],
    pattern: &str,
    case_sensitive: bool,
    type_: Option<&str>,
    extra_args: &[&str],
) -> Result<Vec<RgMatch>> {
    let mut cmd = tools::command(tools::Tool::Ripgrep);
    // Honour .gitignore even outside a git repository (see files_via_rg).
    cmd.arg("--no-require-git");
    cmd.arg("--json");
    if !case_sensitive {
        cmd.arg("-i");
    }
    if let Some(t) = type_ {
        cmd.args(type_args(t));
    }
    for a in extra_args {
        cmd.arg(a);
    }
    cmd.arg("--").arg(pattern);
    let lone_dot = paths.len() == 1 && paths[0].as_ref() == Path::new(".");
    if !lone_dot {
        for p in paths {
            cmd.arg(p.as_ref());
        }
    }

    let dbg = debug_args(&cmd);
    emit::debug_cmd("rg", &dbg, None);
    let out = spawn_output(&mut cmd)?;
    emit::debug_cmd("rg", &dbg, out.status.code());
    warn_rg_error(&out);
    let mut results = Vec::new();

    for raw in String::from_utf8_lossy(&out.stdout).lines() {
        if raw.is_empty() {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<RgLine>(raw) else {
            continue;
        };
        if parsed.kind != "match" {
            continue;
        }
        let d = parsed.data;
        let path_str = d.path.map(|p| p.text).unwrap_or_default();
        let line = d.line_number.unwrap_or(0);
        let text = d
            .lines
            .map(|l| l.text.trim_end_matches('\n').to_owned())
            .unwrap_or_default();
        let (col, match_text) = d
            .submatches
            .and_then(|mut s| {
                let first = s.drain(..).next();
                first
            })
            .map(|s| (s.start, Some(s.match_.text)))
            .unwrap_or((0, None));
        results.push(RgMatch {
            path: PathBuf::from(path_str),
            line,
            col,
            text,
            match_text,
        });
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn test_files_with_exts_honours_ignore_rules_and_skip_dirs() {
        let root = std::env::temp_dir().join(format!(
            "skylark-rg-files-with-exts-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("dist")).unwrap();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        fs::write(root.join(".gitignore"), "dist\n").unwrap();
        fs::write(root.join("src").join("a.rs"), b"fn a() {}").unwrap();
        fs::write(root.join("dist").join("b.rs"), b"fn b() {}").unwrap();
        fs::write(root.join(".hidden").join("c.rs"), b"fn c() {}").unwrap();
        fs::write(root.join("target").join("d.rs"), b"fn d() {}").unwrap();
        fs::write(root.join("root.rs"), b"fn r() {}").unwrap();
        fs::write(root.join("notes.txt"), b"plain").unwrap();

        let files = files_with_exts(&root, &["rs"], &[]).unwrap();
        let names: Vec<String> = files
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert!(names.contains(&"a.rs".to_owned()));
        assert!(names.contains(&"root.rs".to_owned()));
        assert!(
            !names.contains(&"b.rs".to_owned()),
            "dist/ must be excluded"
        );
        assert!(!names.contains(&"c.rs".to_owned()), "hidden dirs excluded");
        assert!(
            !names.contains(&"d.rs".to_owned()),
            "target/ must be excluded"
        );

        // --no-ignore must bring gitignored files back (rg only; the built-in
        // fallback cannot honour extra rg arguments)
        if tools::available(Tool::Ripgrep).is_some() {
            let files = files_with_exts(&root, &["rs"], &["--no-ignore"]).unwrap();
            let names: Vec<String> = files
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            assert!(
                names.contains(&"b.rs".to_owned()),
                "--no-ignore must include dist/"
            );
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_rg_match_deserialization_from_json() {
        let json_str = r#"{
            "type": "match",
            "data": {
                "path": {"text": "/home/user/file.rs"},
                "lines": {"text": "fn main() {\n"},
                "line_number": 10,
                "submatches": [{"match": {"text": "main"}, "start": 3}]
            }
        }"#;

        let parsed: RgLine = serde_json::from_str(json_str).unwrap();
        assert_eq!(parsed.kind, "match");
        assert_eq!(parsed.data.path.unwrap().text, "/home/user/file.rs");
        assert_eq!(parsed.data.line_number, Some(10));
        assert_eq!(parsed.data.lines.unwrap().text, "fn main() {\n");
        assert_eq!(parsed.data.submatches.unwrap()[0].match_.text, "main");
    }

    #[test]
    fn test_rg_match_deserialization_no_submatches() {
        let json_str = r#"{
            "type": "match",
            "data": {
                "path": {"text": "/home/user/file.rs"},
                "lines": {"text": "some line\n"},
                "line_number": 5,
                "submatches": []
            }
        }"#;

        let parsed: RgLine = serde_json::from_str(json_str).unwrap();
        assert_eq!(parsed.kind, "match");
        assert!(parsed.data.submatches.unwrap().is_empty());
    }

    #[test]
    fn test_rg_match_deserialization_no_path() {
        let json_str = r#"{
            "type": "match",
            "data": {
                "lines": {"text": "line\n"},
                "line_number": 1
            }
        }"#;

        let parsed: RgLine = serde_json::from_str(json_str).unwrap();
        assert_eq!(parsed.kind, "match");
        assert!(parsed.data.path.is_none());
        assert!(parsed.data.submatches.is_none());
    }

    #[test]
    fn test_rg_non_match_type_ignored() {
        let json_str = r#"{
            "type": "begin",
            "data": {
                "path": {"text": "/home/user/file.rs"}
            }
        }"#;

        let parsed: RgLine = serde_json::from_str(json_str).unwrap();
        assert_eq!(parsed.kind, "begin");
    }

    #[test]
    fn test_rg_json_with_multiple_submatches() {
        let json_str = r#"{
            "type": "match",
            "data": {
                "path": {"text": "test.rs"},
                "lines": {"text": "fn test() {}\n"},
                "line_number": 1,
                "submatches": [
                    {"match": {"text": "fn"}, "start": 0},
                    {"match": {"text": "test"}, "start": 3}
                ]
            }
        }"#;

        let parsed: RgLine = serde_json::from_str(json_str).unwrap();
        let submatches = parsed.data.submatches.unwrap();
        assert_eq!(submatches.len(), 2);
        assert_eq!(submatches[0].match_.text, "fn");
        assert_eq!(submatches[1].match_.text, "test");
    }

    #[test]
    fn test_files_parses_output_correctly() {
        // Test the parsing logic by creating a mock rg --files output
        // Since files() runs the actual rg command, we test the line parsing logic
        let mock_output = "file1.rs\nfile2.rs\n\nfile3.rs\n";
        let files: Vec<PathBuf> = mock_output
            .lines()
            .filter(|l| !l.is_empty())
            .map(PathBuf::from)
            .collect();

        assert_eq!(files.len(), 3);
        assert_eq!(files[0], PathBuf::from("file1.rs"));
        assert_eq!(files[1], PathBuf::from("file2.rs"));
        assert_eq!(files[2], PathBuf::from("file3.rs"));
    }

    #[test]
    fn test_rg_value_deserialization() {
        let json_str = r#"{"text": "hello world"}"#;
        let parsed: RgValue = serde_json::from_str(json_str).unwrap();
        assert_eq!(parsed.text, "hello world");
    }

    #[test]
    fn test_rg_submatch_deserialization() {
        let json_str = r#"{"match": {"text": "pattern"}, "start": 42}"#;
        let parsed: RgSubmatch = serde_json::from_str(json_str).unwrap();
        assert_eq!(parsed.match_.text, "pattern");
        assert_eq!(parsed.start, 42);
    }

    #[test]
    fn test_rg_match_construction() {
        let rg_match = RgMatch {
            path: PathBuf::from("/home/user/test.rs"),
            line: 10,
            col: 5,
            text: "fn test() {}".to_string(),
            match_text: Some("test".to_string()),
        };

        assert_eq!(rg_match.path, PathBuf::from("/home/user/test.rs"));
        assert_eq!(rg_match.line, 10);
        assert_eq!(rg_match.col, 5);
        assert_eq!(rg_match.match_text, Some("test".to_string()));
    }

    #[test]
    fn test_rg_match_without_match_text() {
        let rg_match = RgMatch {
            path: PathBuf::from("file.rs"),
            line: 1,
            col: 0,
            text: "line".to_string(),
            match_text: None,
        };

        assert!(rg_match.match_text.is_none());
    }

    #[test]
    fn test_type_args_adds_extension_alias() {
        assert_eq!(
            type_args("tsx"),
            vec!["--type-add", "tsx:*.tsx", "--type", "tsx"]
        );
        assert_eq!(type_args("all"), vec!["--type", "all"]);
    }

    #[test]
    fn test_walk_files_unmapped_type_is_extension() {
        let root = std::env::temp_dir().join(format!("skylark-rg-walk-tsx-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.tsx"), "").unwrap();
        fs::write(root.join("b.ts"), "").unwrap();
        let got = walk_files(&root, Some("tsx")).unwrap();
        let _ = fs::remove_dir_all(&root);
        assert_eq!(got.len(), 1);
        assert!(got[0].ends_with("a.tsx"));
    }
}
