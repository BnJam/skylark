use serde_json::json;
use skylark_core::{emit, rg, ts};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Symbol name to find
    pub symbol: String,
    /// Scope the search to this path
    #[arg(long)]
    pub path: Option<PathBuf>,
    #[arg(long, default_value = "100")]
    pub limit: usize,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let search_path = args.path.clone().unwrap_or_else(|| PathBuf::from("."));
    let mut count = 0;
    let mut truncated = false;

    // --- Definitions via tree-sitter ---
    let files = match rg::files(&search_path, None, &[]) {
        Ok(f) => f,
        Err(e) => {
            emit::warn(&format!("rg files failed: {e}"));
            Vec::new()
        }
    };
    'def_loop: for f in &files {
        if let Ok(syms) = ts::symbols(f) {
            for sym in syms.iter().filter(|s| s.name == args.symbol) {
                if count >= args.limit {
                    truncated = true;
                    break 'def_loop;
                }
                emit::emit(
                    "blast-radius.definition",
                    json!({
                        "path":       sym.path,
                        "name":       sym.name,
                        "kind":       sym.kind,
                        "start_line": sym.start_line,
                        "end_line":   sym.end_line,
                    }),
                );
                count += 1;
            }
        }
    }

    // --- References via rg word-boundary search ---
    let matches = rg::search_json(&search_path, &args.symbol, true, None, &["-w"])?;
    for m in matches.iter() {
        if count >= args.limit {
            truncated = true;
            break;
        }
        emit::emit(
            "blast-radius.reference",
            json!({
                "path": m.path.to_string_lossy(),
                "line": m.line,
                "col":  m.col,
                "text": m.text,
            }),
        );
        count += 1;
    }

    emit::meta(count, truncated, start);
    Ok(())
}
