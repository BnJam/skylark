use skylark_core::rg;
use std::path::{Path, PathBuf};

pub fn collect_source_files(
    target: &Path,
    file_type: Option<&str>,
    extra_args: &[&str],
) -> Vec<PathBuf> {
    // Kept in sync with `Lang::detect()` in `skylark_core::utils` and the language list
    // in `skylark imports` so every tree-sitter-supported language is churn-analysable.
    const DEFAULT_EXTS: &[&str] = &["rs", "go", "py", "ts", "tsx", "js", "jsx", "sh", "bash"];
    let exts: Vec<&str> = match file_type {
        Some(ft) => vec![ft],
        None => DEFAULT_EXTS.to_vec(),
    };

    if target.is_file() {
        let ok = target
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| exts.contains(&e))
            .unwrap_or(false);
        return if ok {
            vec![target.to_path_buf()]
        } else {
            vec![]
        };
    }

    rg::files_with_exts(target, &exts, extra_args).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn scratch_dir(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "skylark-churn-collect-{}-{:?}-{}-{label}",
            std::process::id(),
            std::thread::current().id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() % 1_000_000)
                .unwrap_or(0),
        ))
    }

    fn build_tree() -> PathBuf {
        let root = scratch_dir("tree");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::write(root.join("src").join("main.rs"), b"fn main() {}").unwrap();
        fs::write(root.join("src").join("util.py"), b"def f():\n  pass\n").unwrap();
        fs::write(root.join("root.rs"), b"fn r() {}").unwrap();
        fs::write(root.join("nested").join("skip.txt"), b"plain text").unwrap();
        root
    }

    fn clean(path: &PathBuf) {
        let _ = fs::remove_dir_all(path);
    }

    fn file_names(files: &[PathBuf]) -> Vec<String> {
        let mut v: Vec<String> = files
            .iter()
            .filter_map(|f| f.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn test_collect_returns_supported_files_from_dir_tree() {
        let root = build_tree();
        let files = collect_source_files(&root, None, &[]);
        assert_eq!(
            file_names(&files),
            vec!["main.rs".to_string(), "root.rs".into(), "util.py".into()]
        );
        clean(&root);
    }

    #[test]
    fn test_collect_filters_to_one_extension() {
        let root = build_tree();
        let files = collect_source_files(&root, Some("py"), &[]);
        assert_eq!(file_names(&files), vec!["util.py".to_string()]);
        clean(&root);
    }

    #[test]
    fn test_collect_skips_hidden_dirs_and_target_dirs() {
        let root = build_tree();
        let _ = fs::create_dir_all(root.join(".git"));
        let _ = fs::write(root.join(".git").join("h.rs"), b"fn h() {}");
        let _ = fs::create_dir_all(root.join("target"));
        let _ = fs::write(root.join("target").join("h.rs"), b"fn h() {}");
        let _ = fs::create_dir_all(root.join("node_modules"));
        let _ = fs::write(root.join("node_modules").join("h.rs"), b"fn h() {}");
        let _ = fs::create_dir_all(root.join("dist"));
        let _ = fs::write(root.join("dist").join("h.rs"), b"fn h() {}");
        let files = collect_source_files(&root, None, &[]);
        assert!(files.iter().all(|p| !p.to_string_lossy().contains(".git")));
        assert!(files
            .iter()
            .all(|p| !p.to_string_lossy().contains("/target/")));
        assert!(files
            .iter()
            .all(|p| !p.to_string_lossy().contains("node_modules")));
        assert!(files
            .iter()
            .all(|p| !p.to_string_lossy().contains("/dist/")));
        clean(&root);
    }

    #[test]
    fn test_collect_single_file_source_with_matching_ext_returns_just_that_file() {
        let root = build_tree();
        let target = root.join("src").join("main.rs");
        let out = collect_source_files(&target, None, &[]);
        assert_eq!(out, vec![target.clone()]);
        clean(&root);
    }

    #[test]
    fn test_collect_single_file_source_with_wrong_ext_returns_empty() {
        let root = build_tree();
        let target = root.join("nested").join("skip.txt");
        let out = collect_source_files(&target, None, &[]);
        assert!(out.is_empty());
        clean(&root);
    }

    #[test]
    fn test_collect_single_file_source_with_wrong_ext_when_file_type_filter_matches_extension() {
        // specifying file_type implicitly narrows ext whitelist so a .txt single-file
        // target with file_type="txt" still matches.
        let root = build_tree();
        let target = root.join("nested").join("skip.txt");
        let out = collect_source_files(&target, Some("txt"), &[]);
        assert_eq!(out, vec![target.clone()]);
        clean(&root);
    }

    #[test]
    fn test_collect_nonexistent_dir_returns_empty_silently() {
        let out = collect_source_files(Path::new("/nonexistent/skylark-churn-test-xyz"), None, &[]);
        assert!(out.is_empty());
    }

    #[test]
    fn test_collect_no_longer_caps_depth() {
        // Discovery is now shared with `rg --files` (which has no depth cap);
        // deeply nested sources must still be found.
        let root = scratch_dir("deep");
        let _ = fs::remove_dir_all(&root);
        let mut cur = root.clone();
        for _ in 0..12 {
            cur = cur.join("d");
            fs::create_dir_all(&cur).unwrap();
        }
        fs::write(cur.join("leaf.rs"), b"fn l() {}").unwrap();
        let out = collect_source_files(&root, None, &[]);
        assert!(out.iter().any(|p| p.to_string_lossy().contains("leaf.rs")));
        clean(&root);
    }
}
