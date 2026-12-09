use flate2::write::GzEncoder;
use flate2::Compression;
use serde_json::json;
use skylark_core::{emit, rg};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    pub path: Option<PathBuf>,
    #[arg(long = "type")]
    pub file_type: Option<String>,
    #[arg(long, default_value = "0")]
    pub min_entropy: f64,
    #[arg(long)]
    pub sort: bool,
    #[arg(long, default_value = "200")]
    pub limit: usize,
}

struct Metrics {
    path: PathBuf,
    token_count: usize,
    vocab_size: usize,
    entropy: f64,
    normalized_entropy: f64,
    compression_ratio: f64,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));

    let files: Vec<PathBuf> = if target.is_file() {
        vec![target]
    } else {
        rg::files(&target, args.file_type.as_deref(), &[])?
    };

    let mut results: Vec<Metrics> = files
        .iter()
        .filter_map(|f| compute(f))
        .filter(|m| m.entropy >= args.min_entropy)
        .collect();

    if args.sort {
        results.sort_by(|a, b| {
            b.entropy
                .partial_cmp(&a.entropy)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    let truncated = results.len() > args.limit;
    let count = results.len().min(args.limit);

    for m in results.iter().take(args.limit) {
        emit::emit(
            "entropy.file",
            json!({
                "path":               m.path.to_string_lossy(),
                "token_count":        m.token_count,
                "vocab_size":         m.vocab_size,
                "entropy":            round4(m.entropy),
                "normalized_entropy": round4(m.normalized_entropy),
                "compression_ratio":  round4(m.compression_ratio),
            }),
        );
    }

    emit::meta(count, truncated, start);
    Ok(())
}

fn compute(path: &std::path::Path) -> Option<Metrics> {
    let content = fs::read_to_string(path).ok()?;
    let tokens: Vec<&str> = content
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.len() < 2 {
        return None;
    }

    let mut freq: HashMap<&str, usize> = HashMap::new();
    for t in &tokens {
        *freq.entry(t).or_insert(0) += 1;
    }

    let total = tokens.len() as f64;
    let vocab = freq.len();
    let entropy: f64 = freq
        .values()
        .map(|&c| {
            let p = c as f64 / total;
            -p * p.log2()
        })
        .sum();
    let normalized = if vocab > 1 {
        entropy / (vocab as f64).log2()
    } else {
        0.0
    };

    let bytes = content.as_bytes();
    let orig = bytes.len();
    let compression_ratio = if orig == 0 {
        1.0
    } else {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(bytes).ok()?;
        let comp = enc.finish().ok()?;
        comp.len() as f64 / orig as f64
    };

    Some(Metrics {
        path: path.to_owned(),
        token_count: tokens.len(),
        vocab_size: vocab,
        entropy,
        normalized_entropy: normalized,
        compression_ratio,
    })
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}
