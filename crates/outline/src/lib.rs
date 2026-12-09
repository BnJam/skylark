mod signature;
mod symbols;

use skylark_core::emit;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    pub path: Option<PathBuf>,
    #[arg(long = "type")]
    pub file_type: Option<String>,
    #[arg(long)]
    pub exclude: Vec<String>,
    #[arg(long, default_value = "500")]
    pub limit: usize,
    #[arg(long)]
    pub signatures: bool,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));

    let mut extra: Vec<String> = Vec::new();
    for e in &args.exclude {
        extra.push("--glob".to_owned());
        extra.push(format!("!{e}"));
    }
    let extra_refs: Vec<&str> = extra.iter().map(|s| s.as_str()).collect();

    let files = skylark_core::rg::files(&target, args.file_type.as_deref(), &extra_refs)?;

    let (ts_syms, rg_fallback) = symbols::extract_symbols(&files);

    let sig_map = if args.signatures {
        signature::build_signature_map(&files)
    } else {
        Default::default()
    };

    let truncated = (ts_syms.len() + rg_fallback.len()) > args.limit;
    let mut count = 0;

    for sym in ts_syms.iter().take(args.limit) {
        symbols::emit_ts_symbol(sym, &sig_map, args.signatures);
        count += 1;
    }

    if count < args.limit && !rg_fallback.is_empty() && rg_fallback.len() == files.len() {
        count += symbols::emit_rg_fallback(
            &target,
            &extra_refs,
            args.file_type.as_deref(),
            args.limit,
            count,
        )?;
    }

    emit::meta(count, truncated, start);
    Ok(())
}
