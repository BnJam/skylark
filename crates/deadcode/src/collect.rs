use skylark_core::ts;
use std::path::PathBuf;

pub fn collect_symbols(files: &[PathBuf]) -> Vec<ts::TsSymbol> {
    let mut all_syms: Vec<ts::TsSymbol> = Vec::new();
    for f in files {
        if let Ok(syms) = ts::symbols(f) {
            for s in syms {
                if s.kind == "function" || s.kind == "method" {
                    all_syms.push(s);
                }
            }
        }
    }
    all_syms
}
