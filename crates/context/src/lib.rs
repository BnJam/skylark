use serde_json::json;
use skylark_core::emit;
use std::fs;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// File location as path:line
    pub location: String,
    /// Lines of context on each side
    #[arg(long, short = 'C', default_value = "10")]
    pub context: usize,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();

    let (path_str, target) = parse_location(&args.location)?;

    let content = fs::read_to_string(path_str)
        .map_err(|e| anyhow::anyhow!("File not found: {path_str}: {e}"))?;

    let lines: Vec<&str> = content.lines().collect();
    let start_line = target.saturating_sub(args.context).max(1);
    let end_line = (target + args.context).min(lines.len());

    let window = if start_line <= lines.len() {
        &lines[(start_line - 1)..end_line]
    } else {
        &[]
    };

    let mut count = 0;
    for (i, text) in window.iter().enumerate() {
        let line_no = start_line + i;
        emit::emit(
            "context.line",
            json!({
                "path":      path_str,
                "line":      line_no,
                "text":      *text,
                "is_target": line_no == target,
            }),
        );
        count += 1;
    }

    emit::meta(count, false, start);
    Ok(())
}

fn parse_location(location: &str) -> anyhow::Result<(&str, usize)> {
    let (path_str, line_str) = location
        .rsplit_once(':')
        .ok_or_else(|| anyhow::anyhow!("location must be path:line (e.g. src/foo.rs:42)"))?;
    let target = line_str
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid line number: {line_str}"))?;
    Ok((path_str, target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_location_handles_windows_drive_letters() {
        let (path, line) = parse_location(r"C:\repo\src\main.rs:42").unwrap();
        assert_eq!(path, r"C:\repo\src\main.rs");
        assert_eq!(line, 42);
    }
}
