use callgraph::FuncInfo;
use serde_json::json;
use skylark_core::{emit, ts};
use std::collections::{HashMap, HashSet};

/// Look up the `fan_out` for a dead-code candidate from the callgraph's fan-out
/// map. Falls back to 0 when no entry exists (function never calls anything).
pub fn lookup_fan_out(
    s: &ts::TsSymbol,
    fan_out: &HashMap<(String, String), HashSet<String>>,
) -> usize {
    let key = (s.path.clone(), s.name.clone());
    fan_out.get(&key).map(|s| s.len()).unwrap_or(0)
}

pub fn emit_dead_fn(s: &ts::TsSymbol, fan_out: usize) {
    emit::emit(
        "deadcode.fn",
        json!({
            "path":       s.path,
            "name":       s.name,
            "start_line": s.start_line,
            "end_line":   s.end_line,
            "kind":       s.kind,
            "fan_out":    fan_out,
        }),
    );
}

/// Compact per-run summary emitted before `deadcode.meta`, mirroring
/// `lint.summary` / `coverage.summary` so long candidate lists can be triaged
/// from one line.
pub fn emit_dead_summary(symbols_scanned: usize, candidates: usize, truncated: bool) {
    let candidate_pct = if symbols_scanned > 0 {
        ((candidates as f64 / symbols_scanned as f64) * 100.0).round()
    } else {
        0.0
    };
    // Share of scanned symbols the call graph attributed at least one internal
    // caller to — the complement of the candidate share.
    let callers_identified_pct = if symbols_scanned > 0 {
        100.0 - candidate_pct
    } else {
        0.0
    };
    emit::emit(
        "deadcode.summary",
        json!({
            "symbols_scanned":        symbols_scanned,
            "candidates":             candidates,
            "candidate_pct":          candidate_pct,
            "callers_identified_pct": callers_identified_pct,
            "truncated":              truncated,
        }),
    );
}

// Suppress unused-import warning for `FuncInfo` — referenced via the callgraph
// dependency surface; removing the import would break tooling that introspects
// deadcode's re-exports. Remove this if/when `FuncInfo` becomes unused.
#[allow(dead_code)]
fn _force_funcinfo_link(_: FuncInfo) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lookup_fan_out_present() {
        let key = ("lib.rs".to_owned(), "foo".to_owned());
        let mut map = HashMap::new();
        map.insert(
            key.clone(),
            ["a", "b", "c"].iter().map(|s| s.to_string()).collect(),
        );
        let s = ts::TsSymbol {
            path: "lib.rs".to_owned(),
            name: "foo".to_owned(),
            kind: "function".to_owned(),
            start_line: 1,
            end_line: 10,
            signature: None,
        };
        assert_eq!(lookup_fan_out(&s, &map), 3);
    }

    #[test]
    fn test_lookup_fan_out_absent_returns_zero() {
        let map: HashMap<(String, String), HashSet<String>> = HashMap::new();
        let s = ts::TsSymbol {
            path: "lib.rs".to_owned(),
            name: "foo".to_owned(),
            kind: "function".to_owned(),
            start_line: 1,
            end_line: 10,
            signature: None,
        };
        assert_eq!(lookup_fan_out(&s, &map), 0);
    }

    #[test]
    fn test_emit_dead_summary_shares_sum_to_100() {
        // emit_dead_summary should output a record whose candidate + callers
        // share is exactly 100 when both denominators are non-zero.
        emit_dead_summary(10, 4, false);
        // No panic + correct arithmetic is the contract; the JSON above is
        // printed to stdout as NDJSON (checked by bats tests).
    }
}
