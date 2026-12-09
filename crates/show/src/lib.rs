use serde_json::json;
use skylark_core::emit;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// File path, optionally with line range: path[:start[-end]]
    pub target: String,
    /// Maximum lines to return
    #[arg(long, default_value = "2000")]
    pub max_lines: usize,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let (path, range_start, range_end) = parse_target(&args.target)?;

    let content = fs::read_to_string(&path)
        .map_err(|e| anyhow::anyhow!("File not found: {}: {e}", path.display()))?;

    let all_lines: Vec<&str> = content.lines().collect();
    let total = all_lines.len();

    let rs = range_start.unwrap_or(1).max(1);
    let re = range_end.unwrap_or(total).min(total).max(rs);

    let slice: &[&str] = if rs <= total {
        &all_lines[(rs - 1)..re]
    } else {
        &[]
    };
    let truncated = slice.len() > args.max_lines;
    let visible = if truncated {
        &slice[..args.max_lines]
    } else {
        slice
    };

    emit::emit(
        "show.file",
        json!({
            "path":       path.to_string_lossy(),
            "start_line": rs,
            "lines":      visible.len(),
            "truncated":  truncated,
            "content":    visible.join("\n"),
        }),
    );
    emit::meta(1, false, start);
    Ok(())
}

/// Parse `path[:start[-end]]` — finds the last `:` followed by a digit.
fn parse_target(target: &str) -> anyhow::Result<(PathBuf, Option<usize>, Option<usize>)> {
    let mut colon_pos = None;
    for (i, b) in target.bytes().enumerate().rev() {
        if b == b':' {
            let after = &target[i + 1..];
            if after
                .bytes()
                .next()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
            {
                colon_pos = Some(i);
                break;
            }
        }
    }

    if let Some(pos) = colon_pos {
        let path = PathBuf::from(&target[..pos]);
        let range = &target[pos + 1..];
        if let Some((s, e)) = range.split_once('-') {
            return Ok((path, s.parse().ok(), e.parse().ok()));
        }
        let n = range.parse::<usize>().ok();
        return Ok((path, n, n));
    }

    Ok((PathBuf::from(target), None, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_target_handles_windows_drive_letters() {
        let (path, start, end) = parse_target(r"C:\repo\src\main.rs:12-18").unwrap();
        assert_eq!(path, PathBuf::from(r"C:\repo\src\main.rs"));
        assert_eq!(start, Some(12));
        assert_eq!(end, Some(18));
    }
}
