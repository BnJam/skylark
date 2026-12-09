use skylark_core::tools;
use std::collections::HashMap;
use std::path::Path;

pub struct LineBlame {
    pub line_no: usize,
    pub commit: String,
    pub author: String,
    pub age_days: f64,
}

pub fn run_blame(repo: &Path, file: &Path, _since: Option<&str>) -> Option<String> {
    let mut cmd = tools::command(tools::Tool::Git);
    cmd.arg("-C").arg(repo).args(["blame", "--porcelain"]);
    cmd.arg("--").arg(file);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn parse_blame(blame: &str, now_secs: i64) -> Vec<LineBlame> {
    let mut result = Vec::new();
    let mut current_commit = String::new();
    let mut current_author = String::new();
    let mut current_time: i64 = 0;
    let mut current_final_line: usize = 0;
    let mut commit_info: HashMap<String, (String, i64)> = HashMap::new();

    for line in blame.lines() {
        if line.len() >= 40
            && line
                .as_bytes()
                .first()
                .map(|b| b.is_ascii_hexdigit())
                .unwrap_or(false)
        {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 3 {
                let hash = parts[0];
                if hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
                    current_commit = hash.to_owned();
                    current_final_line = parts[2].parse().unwrap_or(0);
                    if let Some((a, t)) = commit_info.get(hash) {
                        current_author = a.clone();
                        current_time = *t;
                    }
                    continue;
                }
            }
        }
        if let Some(rest) = line.strip_prefix("author-mail ") {
            let email = rest.trim().trim_start_matches('<').trim_end_matches('>');
            current_author = email.to_owned();
            if let Some(entry) = commit_info.get_mut(&current_commit) {
                entry.0 = current_author.clone();
            } else {
                commit_info.insert(
                    current_commit.clone(),
                    (current_author.clone(), current_time),
                );
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("author-time ") {
            if let Ok(ts) = rest.trim().parse::<i64>() {
                current_time = ts;
                if let Some(entry) = commit_info.get_mut(&current_commit) {
                    entry.1 = ts;
                } else {
                    commit_info.insert(current_commit.clone(), (current_author.clone(), ts));
                }
            }
            continue;
        }
        if line.starts_with('\t') && current_final_line > 0 && !current_commit.is_empty() {
            let age_days = (now_secs - current_time).max(0) as f64 / 86_400.0;
            result.push(LineBlame {
                line_no: current_final_line,
                commit: current_commit.clone(),
                author: current_author.clone(),
                age_days,
            });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Realistic porcelain header: `<40-hex> <orig-line> <final-line> <num-lines>`.
    fn header(hash: &str, orig: usize, final_line: usize) -> String {
        format!("{hash} {orig} {final_line} 1")
    }

    #[test]
    fn test_parse_blame_empty_yields_no_records() {
        assert!(parse_blame("", 1_000_000_000).is_empty());
    }

    #[test]
    fn test_parse_blame_single_line_with_author_mail_and_time() {
        let porcelain = format!(
            "{}\nauthor Alice\nauthor-mail <alice@example.com>\nauthor-time 1700000000\n\tfn foo() {{}}",
            header("deadbeefdeadbeefdeadbeefdeadbeefdeadbeef", 1, 1)
        );
        let out = parse_blame(&porcelain, 1_800_000_000);
        assert_eq!(out.len(), 1);
        let l = &out[0];
        assert_eq!(l.line_no, 1);
        assert_eq!(l.commit, "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef");
        assert_eq!(l.author, "alice@example.com");
        let expected_age = (1_800_000_000 - 1_700_000_000) as f64 / 86_400.0;
        assert!((l.age_days - expected_age).abs() < 1e-9);
    }

    #[test]
    fn test_parse_blame_skips_lines_that_dont_start_with_hex() {
        // Long enough but the first byte is 'h' (not a hex digit).
        let porcelain = "hello line that is short but starts with hex isn't enough";
        assert!(parse_blame(porcelain, 1_000_000_000).is_empty());
    }

    #[test]
    fn test_parse_blame_skips_short_hex_strings_and_branches_into_info_cache() {
        // "abc" is hex but has only 3 chars; the len==40 + parts.len()>=3 guard rejects it.
        let porcelain = "abc 1 1 1\n\tsome content\n";
        assert!(parse_blame(porcelain, 1_000_000_000).is_empty());
    }

    #[test]
    fn test_parse_blame_second_header_uses_cached_commit_info_for_author() {
        // First block records author + time for this commit; the second block
        // only has a header + content line — its author-mail is absent but
        // the helper looks it up via the commit_info map.
        let porcelain = format!(
            "{h1}\nauthor-mail <alice@example.com>\nauthor-time 1700000000\n\tfn foo() {{}}\n{h2}\n\tfn bar() {{}}",
            h1 = header("deadbeefdeadbeefdeadbeefdeadbeefdeadbeef", 1, 1),
            h2 = header("deadbeefdeadbeefdeadbeefdeadbeefdeadbeef", 2, 2),
        );
        let out = parse_blame(&porcelain, 1_800_000_000);
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].line_no, 2);
        assert_eq!(out[1].author, "alice@example.com");
        assert!((out[1].age_days - (1_800_000_000 - 1_700_000_000) as f64 / 86_400.0).abs() < 1e-9);
    }

    #[test]
    fn test_parse_blame_uses_author_mail_before_author_time() {
        // Even though header parsing sees the commit before the author-mail line,
        // parse_blame correctly populates commit_info when lines arrive out of order
        // relative to a header it already started tracking.
        let porcelain = format!(
            "{}\nauthor-time 1700000000\nauthor-mail <bob@example.com>\n\tfn foo() {{}}",
            header("deadbeefdeadbeefdeadbeefdeadbeefdeadbeef", 1, 1)
        );
        let out = parse_blame(&porcelain, 1_800_000_000);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].author, "bob@example.com");
    }

    #[test]
    fn test_parse_blame_clamps_negative_age_to_zero() {
        // now_secs < author-time → age_days would be negative without the max(0) guard.
        let porcelain = format!(
            "{}\nauthor-mail <alice@example.com>\nauthor-time 2000000000\n\tfn foo() {{}}",
            header("deadbeefdeadbeefdeadbeefdeadbeefdeadbeef", 1, 1)
        );
        let out = parse_blame(&porcelain, 1_000_000);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].age_days, 0.0);
    }

    #[test]
    fn test_parse_blame_invalid_author_time_is_ignored() {
        // Non-digit author-time content (e.g. underscore in a Rust-style literal
        // string) is rejected by i64::parse, leaving current_time at 0; age_days
        // then derives from `now_secs - 0`.
        let porcelain = format!(
            "{}\nauthor-mail <alice@example.com>\nauthor-time 2_000_000_000\n\tfn foo() {{}}",
            header("deadbeefdeadbeefdeadbeefdeadbeefdeadbeef", 1, 1)
        );
        let out = parse_blame(&porcelain, 1_000_000_000);
        assert_eq!(out.len(), 1);
        assert!(out[0].age_days > 0.0);
        assert!(out[0].age_days < 12000.0); // ~11.5 days max
    }

    #[test]
    fn test_parse_blame_ignores_content_lines_without_a_preceding_header() {
        // A `\t...` content line arriving before any header with a known final_line
        // must be skipped (current_final_line == 0 guard).
        let porcelain = "\tstray line\n";
        assert!(parse_blame(porcelain, 1_000_000_000).is_empty());
    }
}
