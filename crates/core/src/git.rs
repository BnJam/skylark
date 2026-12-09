use crate::{emit, tools, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

fn debug_args(cmd: &Command) -> Vec<String> {
    std::iter::once(cmd.get_program().to_string_lossy().into_owned())
        .chain(cmd.get_args().map(|a| a.to_string_lossy().into_owned()))
        .collect()
}

/// A git commit with associated file list (populated when `name_only` is set).
#[derive(Debug)]
pub struct Commit {
    pub hash: String,
    pub author: String,
    pub timestamp: i64,
    pub message: String,
    pub files: Vec<PathBuf>,
}

/// Arguments for `git log`.
#[derive(Default)]
pub struct LogArgs<'a> {
    pub path: Option<&'a Path>,
    pub limit: Option<usize>,
    pub author: Option<&'a str>,
    pub since: Option<&'a str>,
    pub name_only: bool,
}

/// Run `git log` and return parsed commits. Uses a sentinel-prefixed format to avoid
/// ambiguity between commit metadata and file paths from `--name-only`.
pub fn log(repo: &Path, args: LogArgs<'_>) -> Result<Vec<Commit>> {
    let mut cmd = tools::command(tools::Tool::Git);
    cmd.arg("-C").arg(repo);
    cmd.arg("log");
    cmd.arg("--format=COMMIT %H %ae %at %s");
    if args.name_only {
        cmd.arg("--name-only");
    }
    if let Some(n) = args.limit {
        cmd.arg(format!("-{n}"));
    }
    if let Some(a) = args.author {
        cmd.arg(format!("--author={a}"));
    }
    if let Some(s) = args.since {
        cmd.arg(format!("--since={s}"));
    }
    if let Some(p) = args.path {
        cmd.arg("--").arg(p);
    }
    let dbg = debug_args(&cmd);
    emit::debug_cmd("git", &dbg, None);
    let out = cmd.output()?;
    emit::debug_cmd("git", &dbg, out.status.code());
    parse_log(&String::from_utf8_lossy(&out.stdout))
}

fn parse_log(raw: &str) -> Result<Vec<Commit>> {
    let mut commits: Vec<Commit> = Vec::new();
    let mut current: Option<Commit> = None;

    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("COMMIT ") {
            if let Some(c) = current.take() {
                commits.push(c);
            }
            let mut parts = rest.splitn(4, ' ');
            let hash = parts.next().unwrap_or("").to_owned();
            let author = parts.next().unwrap_or("").to_owned();
            let timestamp = parts.next().unwrap_or("0").parse::<i64>().unwrap_or(0);
            let message = parts.next().unwrap_or("").to_owned();
            current = Some(Commit {
                hash,
                author,
                timestamp,
                message,
                files: Vec::new(),
            });
        } else if !line.is_empty() {
            if let Some(c) = current.as_mut() {
                c.files.push(PathBuf::from(line));
            }
        }
    }
    if let Some(c) = current.take() {
        commits.push(c);
    }
    Ok(commits)
}

/// Run an arbitrary git command, return stdout as String.
pub fn run(repo: &Path, args: &[&str]) -> Result<String> {
    let mut cmd = tools::command(tools::Tool::Git);
    cmd.arg("-C").arg(repo).args(args);
    let dbg = debug_args(&cmd);
    emit::debug_cmd("git", &dbg, None);
    let out = cmd.output()?;
    emit::debug_cmd("git", &dbg, out.status.code());
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Run an arbitrary git command, return (stdout, stderr, success).
pub fn run_raw(repo: &Path, args: &[&str]) -> Result<(String, String, bool)> {
    let mut cmd = tools::command(tools::Tool::Git);
    cmd.arg("-C").arg(repo).args(args);
    let dbg = debug_args(&cmd);
    emit::debug_cmd("git", &dbg, None);
    let out = cmd.output()?;
    emit::debug_cmd("git", &dbg, out.status.code());
    Ok((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.success(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_parse_log_single_commit_no_files() {
        let input = "COMMIT abc123 alice@example.com 1234567890 Initial commit\n";
        let commits = parse_log(input).unwrap();

        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].hash, "abc123");
        assert_eq!(commits[0].author, "alice@example.com");
        assert_eq!(commits[0].timestamp, 1234567890);
        assert_eq!(commits[0].message, "Initial commit");
        assert!(commits[0].files.is_empty());
    }

    #[test]
    fn test_parse_log_single_commit_with_files() {
        let input =
            "COMMIT def456 bob@example.com 9876543210 Add new feature\nfile1.rs\nfile2.rs\n";
        let commits = parse_log(input).unwrap();

        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].hash, "def456");
        assert_eq!(commits[0].message, "Add new feature");
        assert_eq!(commits[0].files.len(), 2);
        assert_eq!(commits[0].files[0], PathBuf::from("file1.rs"));
        assert_eq!(commits[0].files[1], PathBuf::from("file2.rs"));
    }

    #[test]
    fn test_parse_log_multiple_commits() {
        let input = "COMMIT hash1 alice@example.com 1000000 First commit\nfile1.rs\nCOMMIT hash2 bob@example.com 2000000 Second commit\nfile2.rs\nfile3.rs\n";
        let commits = parse_log(input).unwrap();

        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].hash, "hash1");
        assert_eq!(commits[0].message, "First commit");
        assert_eq!(commits[0].files.len(), 1);
        assert_eq!(commits[1].hash, "hash2");
        assert_eq!(commits[1].message, "Second commit");
        assert_eq!(commits[1].files.len(), 2);
    }

    #[test]
    fn test_parse_log_commit_with_special_characters() {
        let input =
            "COMMIT xyz789 user@example.com 1234567890 Fix bug in \"quotes\" & ampersands\n";
        let commits = parse_log(input).unwrap();

        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].hash, "xyz789");
        assert_eq!(commits[0].message, "Fix bug in \"quotes\" & ampersands");
    }

    #[test]
    fn test_parse_log_empty_input() {
        let input = "";
        let commits = parse_log(input).unwrap();

        assert!(commits.is_empty());
    }

    #[test]
    fn test_parse_log_input_with_only_newlines() {
        let input = "\n\n\n";
        let commits = parse_log(input).unwrap();

        assert!(commits.is_empty());
    }

    #[test]
    fn test_parse_log_with_non_utf8_like_data() {
        // Test with input that has special unicode characters
        let input = "COMMIT abc123 user@test.com 1234567890 Message with emoji 🚀\n";
        let commits = parse_log(input).unwrap();

        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].message, "Message with emoji 🚀");
    }

    #[test]
    fn test_parse_log_files_with_special_paths() {
        let input = "COMMIT hash1 user@test.com 1000000 Commit\npath/to/file with spaces.rs\npath/to/weird&chars.rs\n";
        let commits = parse_log(input).unwrap();

        assert_eq!(commits[0].files.len(), 2);
        assert_eq!(
            commits[0].files[0],
            PathBuf::from("path/to/file with spaces.rs")
        );
        assert_eq!(commits[0].files[1], PathBuf::from("path/to/weird&chars.rs"));
    }

    #[test]
    fn test_parse_log_multiple_files_mixed_with_empty_lines() {
        let input =
            "COMMIT hash1 user@test.com 1000000 Commit\nfile1.rs\n\nfile2.rs\n\n\nfile3.rs\n";
        let commits = parse_log(input).unwrap();

        assert_eq!(commits[0].files.len(), 3);
        assert_eq!(commits[0].files[0], PathBuf::from("file1.rs"));
        assert_eq!(commits[0].files[1], PathBuf::from("file2.rs"));
        assert_eq!(commits[0].files[2], PathBuf::from("file3.rs"));
    }

    #[test]
    fn test_parse_log_timestamp_parsing() {
        let input = "COMMIT hash1 user@test.com 0 Zero timestamp\n";
        let commits = parse_log(input).unwrap();
        assert_eq!(commits[0].timestamp, 0);

        let input = "COMMIT hash2 user@test.com -100 Negative timestamp\n";
        let commits = parse_log(input).unwrap();
        assert_eq!(commits[0].timestamp, -100);
    }

    #[test]
    fn test_parse_log_message_with_spaces_only() {
        let input = "COMMIT hash1 user@test.com 1000000    \n";
        let commits = parse_log(input).unwrap();
        assert_eq!(commits[0].message, "   ");
    }
}
