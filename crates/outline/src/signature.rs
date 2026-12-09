use skylark_core::ts;
use std::collections::HashMap;
use std::path::PathBuf;

pub fn build_signature_map(files: &[PathBuf]) -> HashMap<(String, usize), String> {
    let mut m = HashMap::new();
    for f in files {
        if let Ok(sigs) = ts::extract_signatures(f) {
            m.extend(sigs);
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn scratch_file(label: &str, content: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "skylark-outline-sig-{}-{label}-{}.rs",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() % 1_000_000)
                .unwrap_or(0),
        ));
        fs::write(&path, content).unwrap();
        path
    }

    fn clean(path: &PathBuf) {
        let _ = fs::remove_file(path);
    }

    #[test]
    fn test_build_signature_map_yields_entries_keyed_by_name_and_start_line() {
        let path = scratch_file(
            "two_fns",
            "fn first(x: i64) -> i64 { x }\npub fn second(a: usize, b: usize) -> bool { a > b }\n",
        );
        let map = build_signature_map(&[path.clone()]);
        let first_key = ("first".to_string(), 1usize);
        let second_key = ("second".to_string(), 2usize);
        assert!(map.contains_key(&first_key), "missing first() entry");
        assert!(map.contains_key(&second_key), "missing second() entry");
        // Signature text spans params → return type, e.g. `(x: i64) -> i64`.
        let first_sig = map.get(&first_key).unwrap();
        assert!(first_sig.contains("(x: i64)"), "got: {first_sig}");
        assert!(first_sig.contains("-> i64"), "got: {first_sig}");
        let second_sig = map.get(&second_key).unwrap();
        assert!(second_sig.contains("a: usize"), "got: {second_sig}");
        assert!(second_sig.contains("-> bool"), "got: {second_sig}");
        clean(&path);
    }

    #[test]
    fn test_build_signature_map_ignores_files_without_supported_extension() {
        let path =
            std::env::temp_dir().join(format!("skylark-outline-sig-{}.md", std::process::id()));
        fs::write(&path, "fn foo() {}").unwrap();
        let map = build_signature_map(&[path.clone()]);
        // Markdown extension isn't supported by ts::extract_signatures → empty map.
        assert!(map.is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn test_build_signature_map_handles_missing_files_gracefully() {
        let map = build_signature_map(&[PathBuf::from("/nonexistent/skylark-outline-no-such.rs")]);
        assert!(map.is_empty());
    }

    #[test]
    fn test_build_signature_map_aggregates_across_multiple_files() {
        let a = scratch_file("fn_a", "fn alpha(x: u32) -> u32 { x }\n");
        let b = scratch_file("fn_b", "fn beta(y: bool) -> bool { y }\n");
        let map = build_signature_map(&[a.clone(), b.clone()]);
        assert!(map.contains_key(&("alpha".to_string(), 1usize)));
        assert!(map.contains_key(&("beta".to_string(), 1usize)));
        assert_eq!(map.len(), 2);
        clean(&a);
        clean(&b);
    }

    #[test]
    fn test_build_signature_map_empty_input_is_empty() {
        assert!(build_signature_map(&[]).is_empty());
    }
}
