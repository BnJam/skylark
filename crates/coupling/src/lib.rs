use serde_json::json;
use skylark_core::{emit, rg, utils};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    pub path: Option<PathBuf>,
    #[arg(long = "type")]
    pub file_type: Option<String>,
    /// Local import prefix (e.g. Go module name); auto-detected from go.mod when absent
    #[arg(long)]
    pub local_prefix: Option<String>,
    #[arg(long, default_value = "200")]
    pub limit: usize,
    /// Include files normally excluded by ignore rules (.gitignore, build output dirs)
    #[arg(long)]
    pub no_ignore: bool,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));

    let extra: &[&str] = if args.no_ignore {
        &["--no-ignore"]
    } else {
        &[]
    };
    let raw_imports = imports::import_edges_scoped(&target, args.file_type.as_deref(), extra);
    if raw_imports.is_empty() {
        emit::meta(0, false, start);
        return Ok(());
    }

    let local_prefix = args
        .local_prefix
        .clone()
        .or_else(|| detect_go_module(&target));
    let (edges, all_pkgs) = build_package_edges(&raw_imports, &target, local_prefix.as_deref());
    if all_pkgs.is_empty() {
        emit::meta(0, false, start);
        return Ok(());
    }

    let (ca, ce) = compute_degree_counts(&edges);
    let (na_map, nc_map) = compute_abstractness(&target, args.file_type.as_deref());

    let mut results: Vec<serde_json::Value> = all_pkgs
        .iter()
        .map(|pkg| package_metrics(pkg, &ca, &ce, &na_map, &nc_map))
        .collect();

    results.sort_by(|a, b| {
        let da = a["distance"].as_f64().unwrap_or(0.0);
        let db = b["distance"].as_f64().unwrap_or(0.0);
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    });

    let truncated = results.len() > args.limit;
    let count = results.len().min(args.limit);
    for r in results.iter().take(args.limit) {
        emit::emit("coupling.package", r);
    }

    emit::meta(count, truncated, start);
    Ok(())
}

/// Aggregate per-file import targets into per-package edges (`src_pkg -> tgt_pkg`)
/// and the union of all packages touched.
fn build_package_edges(
    raw_imports: &[(String, String, &'static str)],
    target: &Path,
    local_prefix: Option<&str>,
) -> (HashSet<(String, String)>, HashSet<String>) {
    let mut edges: HashSet<(String, String)> = HashSet::new();
    let mut all_pkgs: HashSet<String> = HashSet::new();
    for (imp_path, imp_target, lang) in raw_imports {
        let is_go = *lang == "go";
        let src_pkg = if is_go {
            imp_path.trim_start_matches("./").to_owned()
        } else {
            parent_dir(imp_path)
        };
        all_pkgs.insert(src_pkg.clone());
        if let Some(tgt_pkg) = resolve_local(imp_target, &src_pkg, target, local_prefix, is_go) {
            if tgt_pkg != src_pkg && !tgt_pkg.is_empty() {
                edges.insert((src_pkg, tgt_pkg.clone()));
                all_pkgs.insert(tgt_pkg);
            }
        }
    }
    (edges, all_pkgs)
}

/// Tally afferent (Ca, incoming) and efferent (Ce, outgoing) coupling per package.
fn compute_degree_counts(
    edges: &HashSet<(String, String)>,
) -> (HashMap<String, usize>, HashMap<String, usize>) {
    let mut ca: HashMap<String, usize> = HashMap::new();
    let mut ce: HashMap<String, usize> = HashMap::new();
    for (src, tgt) in edges {
        *ce.entry(src.clone()).or_insert(0) += 1;
        *ca.entry(tgt.clone()).or_insert(0) += 1;
    }
    (ca, ce)
}

/// Build the `coupling.package` metric record (Uncle Bob I/A/D' + zone label) for one package.
fn package_metrics(
    pkg: &str,
    ca: &HashMap<String, usize>,
    ce: &HashMap<String, usize>,
    na_map: &HashMap<String, usize>,
    nc_map: &HashMap<String, usize>,
) -> serde_json::Value {
    let c_a = *ca.get(pkg).unwrap_or(&0);
    let c_e = *ce.get(pkg).unwrap_or(&0);
    let total = c_a + c_e;
    let instability = if total > 0 {
        c_e as f64 / total as f64
    } else {
        0.0
    };

    let na = *na_map.get(pkg).unwrap_or(&0) as f64;
    let nc = *nc_map.get(pkg).unwrap_or(&0) as f64;
    let abstractness = if nc > 0.0 { na / nc } else { 0.0 };

    let distance = (abstractness + instability - 1.0).abs();
    let zone = zone_of(instability, abstractness);

    json!({
        "path":         pkg,
        "ca":           c_a,
        "ce":           c_e,
        "instability":  round4(instability),
        "abstractness": round4(abstractness),
        "distance":     round4(distance),
        "na":           na as usize,
        "nc":           nc as usize,
        "zone":         zone,
    })
}

/// Classify a package into Uncle Bob's main-sequence zones: pain, uselessness, or main-sequence.
fn zone_of(instability: f64, abstractness: f64) -> &'static str {
    if instability <= 0.3 && abstractness <= 0.3 {
        "pain"
    } else if instability >= 0.7 && abstractness >= 0.7 {
        "uselessness"
    } else {
        "main_sequence"
    }
}

fn parent_dir(path: &str) -> String {
    let p = Path::new(path);
    p.parent()
        .map(|d| d.to_string_lossy().trim_start_matches("./").to_owned())
        .unwrap_or_default()
}

/// Detect Go module name from go.mod in target or CWD.
fn detect_go_module(target: &Path) -> Option<String> {
    let candidates = [target.join("go.mod"), PathBuf::from("go.mod")];
    for p in &candidates {
        if let Ok(content) = std::fs::read_to_string(p) {
            for line in content.lines() {
                if let Some(rest) = line.strip_prefix("module ") {
                    return Some(rest.trim().to_owned());
                }
            }
        }
    }
    None
}

/// Classify import target as local and return the package path, or None if external.
/// A Go import path names the package dir itself; others name a file within it.
fn resolve_local(
    import_target: &str,
    src_pkg: &str,
    repo_root: &Path,
    local_prefix: Option<&str>,
    is_go: bool,
) -> Option<String> {
    // Relative imports (JS/TS/Ruby)
    if import_target.starts_with("./") || import_target.starts_with("../") {
        return Some(resolve_relative(src_pkg, import_target));
    }

    // Go module prefix
    if let Some(prefix) = local_prefix {
        if import_target.starts_with(prefix) {
            let rel = import_target
                .strip_prefix(prefix)
                .unwrap_or("")
                .trim_start_matches('/');
            let pkg = if is_go {
                rel.to_owned()
            } else {
                Path::new(rel)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| rel.to_owned())
            };
            let full = if repo_root == Path::new(".") {
                pkg
            } else {
                format!(
                    "{}/{}",
                    repo_root.to_string_lossy().trim_start_matches("./"),
                    pkg
                )
            };
            return Some(full);
        }
    }

    // Heuristic: multi-segment path where first segment exists as a dir
    if import_target.contains('/') {
        let first = import_target.split('/').next().unwrap_or("");
        if repo_root.join(first).is_dir() || Path::new(first).is_dir() {
            // strip filename, return dir path
            let pkg_path = Path::new(import_target)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| import_target.to_owned());
            return Some(pkg_path);
        }
    }

    None
}

fn resolve_relative(src_pkg: &str, import: &str) -> String {
    let mut parts: Vec<&str> = src_pkg.split('/').filter(|s| !s.is_empty()).collect();
    for seg in import.split('/') {
        match seg {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            s => parts.push(s),
        }
    }
    // Drop trailing filename if no extension... heuristic: if last segment has no dot, keep
    parts.join("/")
}

/// Count abstract (interface/trait) and concrete (class/struct/enum) symbols per package.
fn compute_abstractness(
    target: &Path,
    file_type: Option<&str>,
) -> (HashMap<String, usize>, HashMap<String, usize>) {
    let mut na: HashMap<String, usize> = HashMap::new();
    let mut nc: HashMap<String, usize> = HashMap::new();

    let matches =
        rg::search_json(target, utils::SYMBOL_PATTERN, true, file_type, &[]).unwrap_or_default();

    for m in &matches {
        let pkg = parent_dir(&m.path.to_string_lossy());
        let text = m.text.trim();
        if text.contains("trait ") || text.contains("interface ") {
            *na.entry(pkg).or_insert(0) += 1;
        } else if text.contains("class ") || text.contains("struct ") || text.contains("enum ") {
            *nc.entry(pkg).or_insert(0) += 1;
        }
    }

    (na, nc)
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edges(
        raw: &[(&str, &str, &'static str)],
        prefix: Option<&str>,
    ) -> HashSet<(String, String)> {
        let raw: Vec<(String, String, &'static str)> = raw
            .iter()
            .map(|(p, m, l)| (p.to_string(), m.to_string(), *l))
            .collect();
        build_package_edges(&raw, Path::new("."), prefix).0
    }

    #[test]
    fn test_go_edges_keep_package_dirs() {
        let got = edges(
            &[
                ("pkg/a", "example.com/m/pkg/b/c", "go"),
                ("pkg/a", "fmt", "go"),
            ],
            Some("example.com/m"),
        );
        let want: HashSet<_> = [("pkg/a".to_owned(), "pkg/b/c".to_owned())].into();
        assert_eq!(got, want);
    }

    #[test]
    fn test_file_edges_use_parent_dir() {
        let got = edges(&[("web/app/index.ts", "../lib/util", "typescript")], None);
        let want: HashSet<_> = [("web/app".to_owned(), "web/lib/util".to_owned())].into();
        assert_eq!(got, want);
    }
}
