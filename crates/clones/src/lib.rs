use serde_json::json;
use skylark_core::{emit, rg, ts};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

const KGRAM: usize = 5;
const WINDOW: usize = 4;
const MIN_TOKENS: usize = 12;

#[derive(Debug, clap::Args)]
pub struct Args {
    pub path: Option<PathBuf>,
    #[arg(long = "type")]
    pub file_type: Option<String>,
    /// Minimum function length in lines to consider
    #[arg(long, default_value = "6")]
    pub min_lines: usize,
    /// Minimum similarity to report a clone pair (0.0–1.0). Whole-function
    /// similarity is Jaccard over fingerprinted k-grams; pairs sharing a
    /// contiguous run of ≥ ~12 lines are reported regardless of this threshold.
    #[arg(long, default_value = "0.7")]
    pub threshold: f64,
    #[arg(long, default_value = "100")]
    pub limit: usize,
    /// Skip identifier/literal normalisation (VAR/LIT substitution).
    /// Useful for finding exact type-1 clones; reduces type-2 recall significantly.
    #[arg(long)]
    pub no_normalize: bool,
}

struct FuncRecord {
    path: String,
    name: String,
    start_line: usize,
    end_line: usize,
    fps: HashSet<u64>,
    token_count: usize,
    kgrams: Vec<u64>,
}

/// Cap for block-similarity DP (longest common token run). Pairs where either
/// side exceeds this many tokens skip the block comparison.
const MAX_BLOCK_TOKENS: usize = 4_000;

/// A common contiguous token run of at least this many tokens (~15+ source
/// lines) is reported as a clone pair even when the whole-function similarity
/// ratio stays below the threshold — the shared block itself is the signal.
const MIN_BLOCK_TOKENS: usize = 150;

/// Minimum shared fingerprint count before the O(n·m) block DP is worth
/// running for a candidate pair.
const MIN_SHARED_FPS: usize = 8;

/// Fingerprints shared by more functions than this do not seed candidate pairs.
const MAX_FP_BUCKET: usize = 64;

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));
    let files = rg::files(&target, args.file_type.as_deref(), &[])?;

    let records = fingerprint_functions(&files, args.min_lines, !args.no_normalize);
    let candidates = find_candidate_pairs(&records);

    let mut pairs: Vec<(f64, usize, usize)> = candidates
        .into_iter()
        .filter_map(|((a, b), seeded)| {
            // Seeded counts skip boilerplate fingerprints, so they bound the
            // exact overlap from below; drop pairs that cannot reach the
            // threshold even if every boilerplate fingerprint were shared.
            let (la, lb) = (records[a].fps.len(), records[b].fps.len());
            let max_shared = la.min(lb);
            let max_jac = max_shared as f64 / la.max(lb) as f64;
            if seeded < MIN_SHARED_FPS && max_jac < args.threshold {
                return None;
            }
            let shared = fps_intersection(&records[a].fps, &records[b].fps);
            let union = records[a].fps.len() + records[b].fps.len() - shared;
            let jac = if union == 0 {
                0.0
            } else {
                shared as f64 / union as f64
            };
            // Jaccard over whole-function fingerprints dilutes partial clones
            // (a shared block inside two larger functions scores low). Fall
            // back to block similarity: the longest common contiguous token
            // run relative to the smaller function. A run of MIN_BLOCK_TOKENS
            // tokens (~15+ lines) is reported even when the ratio is small.
            let mut sim = jac;
            let mut run = 0usize;
            let min_tokens = records[a].token_count.min(records[b].token_count);
            // A shared run of n tokens spans n-KGRAM+1 k-grams, and winnowing
            // keeps one fingerprint per WINDOW of them; halve for hash repeats.
            let need_run = MIN_BLOCK_TOKENS.min((args.threshold * min_tokens as f64) as usize);
            let need_shared = (need_run.saturating_sub(KGRAM - 1) / WINDOW / 2).max(MIN_SHARED_FPS);
            if jac < args.threshold
                && shared >= need_shared
                && records[a].token_count <= MAX_BLOCK_TOKENS
                && records[b].token_count <= MAX_BLOCK_TOKENS
            {
                run = longest_common_run(&records[a].kgrams, &records[b].kgrams);
                sim = sim.max(run as f64 / min_tokens as f64);
            }
            let significant_block = run >= MIN_BLOCK_TOKENS;
            if sim >= args.threshold || significant_block {
                Some((sim, a, b))
            } else {
                None
            }
        })
        .collect();

    pairs.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal));
    let truncated = pairs.len() > args.limit;
    pairs.truncate(args.limit);

    for (sim, a, b) in &pairs {
        let ra = &records[*a];
        let rb = &records[*b];
        emit::emit(
            "clone.pair",
            json!({
                "file_a":     ra.path,
                "start_a":    ra.start_line,
                "end_a":      ra.end_line,
                "name_a":     ra.name,
                "file_b":     rb.path,
                "start_b":    rb.start_line,
                "end_b":      rb.end_line,
                "name_b":     rb.name,
                "similarity": (sim * 1000.0).round() / 1000.0,
            }),
        );
    }

    emit::meta(pairs.len(), truncated, start);
    Ok(())
}

fn fingerprint_functions(files: &[PathBuf], min_lines: usize, normalize: bool) -> Vec<FuncRecord> {
    let mut records = Vec::new();

    for f in files {
        let syms = match ts::symbols(f) {
            Ok(s) if !s.is_empty() => s,
            _ => continue,
        };
        let funcs: Vec<_> = syms
            .iter()
            .filter(|s| matches!(s.kind.as_str(), "function" | "method" | "getter" | "setter"))
            .filter(|s| s.end_line.saturating_sub(s.start_line) + 1 >= min_lines)
            .collect();
        if funcs.is_empty() {
            continue;
        }
        let ranges: Vec<_> = funcs.iter().map(|s| (s.start_line, s.end_line)).collect();
        let Ok(all_tokens) = ts::range_tokens(f, &ranges, normalize) else {
            continue;
        };

        for (sym, tokens) in funcs.into_iter().zip(all_tokens) {
            if tokens.len() < MIN_TOKENS {
                continue;
            }
            let fps = winnow(&tokens, KGRAM, WINDOW);
            if fps.is_empty() {
                continue;
            }
            records.push(FuncRecord {
                path: sym.path.clone(),
                name: sym.name.clone(),
                start_line: sym.start_line,
                end_line: sym.end_line,
                fps,
                token_count: tokens.len(),
                kgrams: kgram_hashes(&tokens),
            });
        }
    }

    records
}

/// Pairs sharing at least one fingerprint, with their shared count.
///
/// Fingerprints present in more than `MAX_FP_BUCKET` functions are boilerplate
/// (e.g. error-return idioms) and are not used to seed pairs.
fn find_candidate_pairs(records: &[FuncRecord]) -> HashMap<(usize, usize), usize> {
    let mut index: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, rec) in records.iter().enumerate() {
        for &fp in &rec.fps {
            index.entry(fp).or_default().push(i);
        }
    }

    let mut pairs: HashMap<(usize, usize), usize> = HashMap::new();
    for bucket in index.values() {
        if bucket.len() < 2 || bucket.len() > MAX_FP_BUCKET {
            continue;
        }
        for i in 0..bucket.len() {
            for j in (i + 1)..bucket.len() {
                let a = bucket[i].min(bucket[j]);
                let b = bucket[i].max(bucket[j]);
                *pairs.entry((a, b)).or_default() += 1;
            }
        }
    }

    pairs
}

// ---------------------------------------------------------------------------
// Winnowing fingerprinting
// ---------------------------------------------------------------------------

fn hash_kgram(tokens: &[&str]) -> u64 {
    let mut h: u64 = 14695981039346656037;
    for tok in tokens {
        for b in tok.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(1099511628211);
        }
        h ^= 0xFF;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

fn winnow(tokens: &[String], k: usize, w: usize) -> HashSet<u64> {
    let mut fps = HashSet::new();

    if tokens.len() < k {
        let strs: Vec<&str> = tokens.iter().map(|s| s.as_str()).collect();
        fps.insert(hash_kgram(&strs));
        return fps;
    }

    let kgrams: Vec<u64> = tokens
        .windows(k)
        .map(|w| hash_kgram(&w.iter().map(|s| s.as_str()).collect::<Vec<_>>()))
        .collect();

    if kgrams.len() < w {
        fps.insert(
            *kgrams
                .iter()
                .min()
                .expect("kgrams non-empty after early return"),
        );
        return fps;
    }

    let mut prev_min_pos = usize::MAX;
    for i in 0..=(kgrams.len() - w) {
        let window = &kgrams[i..i + w];
        let min_val = *window.iter().min().expect("window has length w >= 1");
        let min_pos = i + window
            .iter()
            .rposition(|&h| h == min_val)
            .expect("min_val must be present in window");
        if min_pos != prev_min_pos {
            fps.insert(min_val);
            prev_min_pos = min_pos;
        }
    }

    fps
}

fn fps_intersection(a: &HashSet<u64>, b: &HashSet<u64>) -> usize {
    a.intersection(b).count()
}

/// Longest common contiguous token run, given two k-gram hash sequences.
///
/// Consecutive matching k-grams on one diagonal imply a contiguous shared run.
/// Approximates the exact token-level longest common substring within
/// `KGRAM - 1` tokens (runs shorter than `KGRAM` are invisible).
fn longest_common_run(ka: &[u64], kb: &[u64]) -> usize {
    if ka.is_empty() || kb.is_empty() {
        return 0;
    }
    let mut pos_a: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, &h) in ka.iter().enumerate() {
        pos_a.entry(h).or_default().push(i);
    }
    // Per diagonal (i - j + kb.len()): last matched j and current run length.
    let mut diag: Vec<(usize, usize)> = vec![(usize::MAX, 0); ka.len() + kb.len()];
    let mut best = 0usize;
    for (j, &h) in kb.iter().enumerate() {
        let Some(positions) = pos_a.get(&h) else {
            continue;
        };
        for &i in positions {
            let d = &mut diag[i + kb.len() - j];
            d.1 = if d.0 != usize::MAX && d.0 + 1 == j {
                d.1 + 1
            } else {
                1
            };
            d.0 = j;
            best = best.max(d.1);
        }
    }
    if best == 0 {
        0
    } else {
        best + KGRAM - 1
    }
}

fn kgram_hashes(tokens: &[String]) -> Vec<u64> {
    tokens
        .windows(KGRAM)
        .map(|w| {
            let strs: Vec<&str> = w.iter().map(|s| s.as_str()).collect();
            hash_kgram(&strs)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcr(a: &[String], b: &[String]) -> usize {
        longest_common_run(&kgram_hashes(a), &kgram_hashes(b))
    }

    fn toks(s: &str) -> Vec<String> {
        s.split_whitespace().map(|t| t.to_owned()).collect()
    }

    fn jaccard(a: &HashSet<u64>, b: &HashSet<u64>) -> f64 {
        let inter = a.intersection(b).count();
        let union = a.len() + b.len() - inter;
        if union == 0 {
            return 0.0;
        }
        inter as f64 / union as f64
    }

    #[test]
    fn test_jaccard_identical() {
        let a: HashSet<u64> = [1, 2, 3].into_iter().collect();
        let b = a.clone();
        assert_eq!(jaccard(&a, &b), 1.0);
    }

    #[test]
    fn test_jaccard_disjoint() {
        let a: HashSet<u64> = [1, 2].into_iter().collect();
        let b: HashSet<u64> = [3, 4].into_iter().collect();
        assert_eq!(jaccard(&a, &b), 0.0);
    }

    #[test]
    fn test_jaccard_partial_overlap() {
        let a: HashSet<u64> = [1, 2, 3].into_iter().collect();
        let b: HashSet<u64> = [2, 3, 4].into_iter().collect();
        let sim = jaccard(&a, &b);
        assert!((sim - 0.5).abs() < 1e-9);
    }

    #[test]
    fn test_winnow_identical_sequences_share_all_fps() {
        let t = toks("fn VAR ( VAR : LIT ) { let VAR = VAR + LIT ; VAR }");
        let a = winnow(&t, KGRAM, WINDOW);
        let b = winnow(&t, KGRAM, WINDOW);
        assert_eq!(jaccard(&a, &b), 1.0);
    }

    #[test]
    fn test_winnow_renamed_identifiers_same_structure() {
        let t1 = toks("fn VAR ( VAR : LIT ) { let VAR = VAR + LIT ; VAR }");
        let t2 = toks("fn VAR ( VAR : LIT ) { let VAR = VAR + LIT ; VAR }");
        let sim = jaccard(&winnow(&t1, KGRAM, WINDOW), &winnow(&t2, KGRAM, WINDOW));
        assert_eq!(sim, 1.0);
    }

    #[test]
    fn test_winnow_short_sequence_still_produces_fingerprint() {
        let t = toks("fn VAR ( )");
        let fps = winnow(&t, KGRAM, WINDOW);
        assert!(!fps.is_empty());
    }

    #[test]
    fn test_hash_kgram_order_sensitive() {
        let h1 = hash_kgram(&["a", "b"]);
        let h2 = hash_kgram(&["b", "a"]);
        assert_ne!(h1, h2);
    }

    #[test]
    fn test_hash_kgram_separator_prevents_concatenation_collision() {
        let h1 = hash_kgram(&["ab", "c"]);
        let h2 = hash_kgram(&["a", "bc"]);
        assert_ne!(h1, h2);
    }

    #[test]
    fn test_longest_common_run_identical_sequences() {
        let t = toks("fn VAR ( ) { return LIT ; }");
        assert_eq!(lcr(&t, &t), t.len());
    }

    #[test]
    fn test_longest_common_run_no_overlap() {
        let a = toks("a b c d e");
        let b = toks("f g h i j");
        assert_eq!(lcr(&a, &b), 0);
    }

    #[test]
    fn test_longest_common_run_shared_block_in_larger_bodies() {
        // A duplicated ~10-token block inside two otherwise-different bodies.
        let block: Vec<String> = "if VAR == undefined { } else { VAR }"
            .split_whitespace()
            .map(|s| s.to_owned())
            .collect();
        let pad = |pre: &str| -> Vec<String> {
            let mut v: Vec<String> = (0..40).map(|i| format!("{pre}{i}")).collect();
            v.extend(block.clone());
            v.extend((50..90).map(|i| format!("tail{pre}{i}")));
            v
        };
        let a = pad("a");
        let b = pad("b");
        // Jaccard on whole-function fingerprints would be near zero; the run is the 10-token block.
        let run = lcr(&a, &b);
        assert_eq!(run, block.len());
        let sim = run as f64 / (a.len().min(b.len()) as f64);
        assert!(
            sim < 0.25,
            "diluted blocks stay below the default threshold — documented limitation"
        );
    }

    #[test]
    fn test_longest_common_run_prefix_share() {
        let a = toks("if VAR === undefined ? { } : { VAR } return VAR ;");
        let b = toks("if VAR === undefined ? { } : { VAR } return LIT ; x y");
        assert_eq!(lcr(&a, &b), 12);
    }

    #[test]
    fn test_longest_common_run_empty() {
        let a = toks("a b");
        let b: Vec<String> = vec![];
        assert_eq!(lcr(&a, &b), 0);
    }
}
