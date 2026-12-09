use serde_json::json;
use skylark_core::{emit, rg, ts, utils::*};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub fn extract_symbols(files: &[PathBuf]) -> (Vec<ts::TsSymbol>, Vec<PathBuf>) {
    let mut ts_syms: Vec<ts::TsSymbol> = Vec::new();
    let mut rg_fallback: Vec<PathBuf> = Vec::new();

    for f in files {
        match ts::symbols(f) {
            Ok(syms) if !syms.is_empty() => ts_syms.extend(syms),
            _ => rg_fallback.push(f.clone()),
        }
    }

    (ts_syms, rg_fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sym(path: &str, name: &str, start: usize, end: usize) -> ts::TsSymbol {
        ts::TsSymbol {
            path: path.to_owned(),
            name: name.to_owned(),
            kind: "function".to_owned(),
            start_line: start,
            end_line: end,
            signature: None,
        }
    }

    #[test]
    fn test_build_symbol_record_no_signature_flag() {
        let s = sym("lib.rs", "foo", 1, 10);
        let record = build_symbol_record(&s, &HashMap::new(), false);
        assert_eq!(record["path"], "lib.rs");
        assert_eq!(record["name"], "foo");
        assert_eq!(record["start_line"], 1);
        assert_eq!(record["end_line"], 10);
        assert!(record.get("signature").is_none());
    }

    #[test]
    fn test_build_symbol_record_signature_missing_from_map() {
        let s = sym("lib.rs", "foo", 1, 10);
        let record = build_symbol_record(&s, &HashMap::new(), true);
        assert!(record.get("signature").is_none());
    }

    #[test]
    fn test_build_symbol_record_signature_present() {
        let s = sym("lib.rs", "foo", 1, 10);
        let mut sig_map = HashMap::new();
        sig_map.insert(("foo".to_owned(), 1usize), "() -> bool".to_owned());
        let record = build_symbol_record(&s, &sig_map, true);
        assert_eq!(record["signature"], "() -> bool");
    }
}

pub fn emit_ts_symbol(
    sym: &ts::TsSymbol,
    sig_map: &HashMap<(String, usize), String>,
    with_signatures: bool,
) {
    emit::emit(
        "outline.symbol",
        build_symbol_record(sym, sig_map, with_signatures),
    );
}

fn build_symbol_record(
    sym: &ts::TsSymbol,
    sig_map: &HashMap<(String, usize), String>,
    with_signatures: bool,
) -> serde_json::Value {
    let mut record = json!({
        "path":       sym.path,
        "name":       sym.name,
        "kind":       sym.kind,
        "start_line": sym.start_line,
        "end_line":   sym.end_line,
    });
    if with_signatures {
        if let Some(sig) = sig_map.get(&(sym.name.clone(), sym.start_line)) {
            record["signature"] = serde_json::Value::String(sig.clone());
        }
    }
    record
}

pub fn emit_rg_fallback(
    target: &Path,
    extra_refs: &[&str],
    file_type: Option<&str>,
    limit: usize,
    mut count: usize,
) -> anyhow::Result<usize> {
    let matches = rg::search_json(target, SYMBOL_PATTERN, true, file_type, extra_refs)?;
    for m in matches.iter().take(limit - count) {
        emit::emit(
            "outline.symbol",
            json!({
                "path":       m.path.to_string_lossy(),
                "name":       extract_name(&m.text),
                "kind":       symbol_kind(&m.text),
                "start_line": m.line,
                "end_line":   m.line,
            }),
        );
        count += 1;
    }
    Ok(count)
}
