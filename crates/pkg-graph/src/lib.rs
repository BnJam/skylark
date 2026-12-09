use serde_json::json;
use skylark_core::emit;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Directory to analyse (default: current directory)
    pub path: Option<PathBuf>,
    /// Manifest format: cargo, go, node, python (default: auto-detect all)
    #[arg(long = "type")]
    pub manifest_type: Option<String>,
    /// Include external (third-party) dependency edges
    #[arg(long)]
    pub external: bool,
    #[arg(long, default_value = "1000")]
    pub limit: usize,
}

#[derive(Debug, Clone)]
pub struct PkgEdge {
    pub from: String,
    pub to: String,
    pub kind: &'static str, // "workspace" | "external" | "dev"
}

pub fn collect_edges(
    path: &Path,
    manifest_type: Option<&str>,
    include_external: bool,
) -> Vec<PkgEdge> {
    let mut edges = Vec::new();
    let mt = manifest_type.unwrap_or("auto");

    if mt == "auto" || mt == "cargo" {
        edges.extend(cargo_edges(path, include_external));
    }
    if mt == "auto" || mt == "go" {
        edges.extend(go_edges(path, include_external));
    }
    if mt == "auto" || mt == "node" {
        edges.extend(node_edges(path, include_external));
    }
    if mt == "auto" || mt == "python" {
        edges.extend(python_edges(path, include_external));
    }
    edges
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));

    if !target.exists() {
        emit::error(&format!("path not found: {}", target.display()));
        std::process::exit(1);
    }

    let edges = collect_edges(&target, args.manifest_type.as_deref(), args.external);

    if edges.is_empty() {
        let manifests = ["Cargo.toml", "go.mod", "package.json", "requirements.txt"]
            .iter()
            .map(|m| find_files(&target, m).len())
            .sum::<usize>();
        if manifests == 0 {
            emit::warn("no package manifest files found");
        } else if args.external {
            emit::warn(&format!(
                "{manifests} manifest(s) found but no dependency edges"
            ));
        } else {
            emit::warn(&format!(
                "{manifests} manifest(s) found but no internal dependency edges; pass --external for third-party deps"
            ));
        }
        emit::meta(0, false, start);
        return Ok(());
    }

    let truncated = edges.len() > args.limit;
    let count = edges.len().min(args.limit);

    for edge in edges.iter().take(args.limit) {
        emit::emit(
            "pkg-graph.edge",
            json!({
                "from": edge.from,
                "to":   edge.to,
                "kind": edge.kind,
            }),
        );
    }

    emit::meta(count, truncated, start);
    Ok(())
}

// ---------------------------------------------------------------------------
// Cargo
// ---------------------------------------------------------------------------

fn cargo_edges(root: &Path, include_external: bool) -> Vec<PkgEdge> {
    let ws_toml = root.join("Cargo.toml");
    if !ws_toml.exists() {
        return vec![];
    }

    let content = match std::fs::read_to_string(&ws_toml) {
        Ok(c) => c,
        Err(_) => return vec![],
    };

    // Workspace members (relative paths); a single crate is its own member.
    let mut members = parse_cargo_workspace_members(&content);
    if members.is_empty() {
        if parse_cargo_package_name(&content).is_none() {
            return vec![];
        }
        members.push(".".to_owned());
    }

    // Normalise member paths relative to root for later lookup
    let member_set: HashSet<String> = members.iter().cloned().collect();

    // Parse workspace.dependencies to resolve workspace=true deps to local vs external.
    let ws_dep_info = parse_workspace_dep_info(&content);

    let mut edges = Vec::new();

    for member_rel in &members {
        let member_dir = root.join(member_rel);
        let member_toml = member_dir.join("Cargo.toml");
        let mtext = match std::fs::read_to_string(&member_toml) {
            Ok(t) => t,
            Err(_) => continue,
        };

        let from = member_rel.clone();

        for (dep_name, dep_info) in parse_cargo_deps(&mtext, false) {
            let kind = classify_cargo_dep(
                &dep_name,
                &dep_info,
                &member_dir,
                root,
                &member_set,
                &ws_dep_info,
            );
            if kind == "workspace" {
                let to = resolve_member_path(&dep_name, &dep_info, root, &member_set, &ws_dep_info);
                edges.push(PkgEdge {
                    from: from.clone(),
                    to,
                    kind: "workspace",
                });
            } else if kind == "external" && include_external {
                edges.push(PkgEdge {
                    from: from.clone(),
                    to: dep_name,
                    kind: "external",
                });
            }
        }

        for (dep_name, dep_info) in parse_cargo_deps(&mtext, true) {
            let kind = classify_cargo_dep(
                &dep_name,
                &dep_info,
                &member_dir,
                root,
                &member_set,
                &ws_dep_info,
            );
            if kind == "workspace" {
                let to = resolve_member_path(&dep_name, &dep_info, root, &member_set, &ws_dep_info);
                edges.push(PkgEdge {
                    from: from.clone(),
                    to,
                    kind: "workspace",
                });
            } else if include_external {
                edges.push(PkgEdge {
                    from: from.clone(),
                    to: dep_name,
                    kind: "dev",
                });
            }
        }
    }

    edges
}

fn parse_cargo_workspace_members(toml: &str) -> Vec<String> {
    let mut in_workspace = false;
    let mut in_members = false;
    let mut members = Vec::new();
    let mut bracket_depth = 0i32;

    for line in toml.lines() {
        let t = line.trim();
        if t == "[workspace]" {
            in_workspace = true;
            in_members = false;
            continue;
        }
        if t.starts_with('[') && t != "[workspace]" {
            in_workspace = false;
            in_members = false;
            continue;
        }
        if !in_workspace {
            continue;
        }

        if t.starts_with("members") {
            in_members = true;
        }
        if in_members {
            bracket_depth += t.chars().filter(|&c| c == '[').count() as i32;
            bracket_depth -= t.chars().filter(|&c| c == ']').count() as i32;
            // Extract quoted strings from this line
            let mut rest = t;
            while let Some(s) = rest.find('"') {
                rest = &rest[s + 1..];
                if let Some(e) = rest.find('"') {
                    members.push(rest[..e].to_owned());
                    rest = &rest[e + 1..];
                } else {
                    break;
                }
            }
            if bracket_depth <= 0 {
                in_members = false;
            }
        }
    }
    members
}

/// Returns dep_name → Option<path_string>. Some(path) = local workspace member; None = external.
fn parse_workspace_dep_info(toml: &str) -> HashMap<String, Option<String>> {
    let mut in_ws_deps = false;
    let mut result: HashMap<String, Option<String>> = HashMap::new();
    for line in toml.lines() {
        let t = line.trim();
        if t == "[workspace.dependencies]" {
            in_ws_deps = true;
            continue;
        }
        if t.starts_with('[') {
            in_ws_deps = false;
            continue;
        }
        if !in_ws_deps || t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(eq) = t.find('=') {
            let raw = t[..eq].trim();
            let path = extract_quoted_after(t, "path");
            // Store both hyphenated and underscored name forms.
            result.insert(raw.to_owned(), path.clone());
            result.insert(raw.replace('-', "_"), path);
        }
    }
    result
}

fn parse_cargo_package_name(toml: &str) -> Option<String> {
    let mut in_pkg = false;
    for line in toml.lines() {
        let t = line.trim();
        if t == "[package]" {
            in_pkg = true;
            continue;
        }
        if t.starts_with('[') {
            in_pkg = false;
            continue;
        }
        if in_pkg {
            if let Some(rest) = t.strip_prefix("name") {
                if let Some(rest) = rest.trim_start().strip_prefix('=') {
                    let name = rest.trim().trim_matches('"').trim_matches('\'');
                    return Some(name.to_owned());
                }
            }
        }
    }
    None
}

fn parse_cargo_deps(toml: &str, dev: bool) -> Vec<(String, String)> {
    let section = if dev {
        "[dev-dependencies]"
    } else {
        "[dependencies]"
    };
    let mut in_section = false;
    let mut deps = Vec::new();

    for line in toml.lines() {
        let t = line.trim();
        if t == section {
            in_section = true;
            continue;
        }
        if t.starts_with('[') {
            in_section = false;
            continue;
        }
        if !in_section || t.is_empty() || t.starts_with('#') {
            continue;
        }

        // Detect `name.field = value` (e.g. `skylark-core.workspace = true`).
        // The dot must come before the first `=`; otherwise it's a path value like `"../foo"`.
        let first_dot = t.find('.');
        let first_eq = t.find('=');
        if let (Some(dot), Some(eq)) = (first_dot, first_eq) {
            if dot < eq {
                let name = t[..dot].trim().to_owned();
                if !name.is_empty() && !name.contains(' ') {
                    deps.push((name, t.to_owned()));
                    continue;
                }
            }
        }
        if let Some(eq) = first_eq {
            let name = t[..eq].trim().to_owned();
            if !name.is_empty() && !name.contains(' ') && !name.starts_with('#') {
                deps.push((name, t.to_owned()));
            }
        }
    }
    deps
}

fn classify_cargo_dep(
    name: &str,
    line: &str,
    member_dir: &Path,
    root: &Path,
    member_set: &HashSet<String>,
    ws_dep_info: &HashMap<String, Option<String>>,
) -> &'static str {
    // Direct path dep (e.g. `imports = { path = "../imports" }`)
    if line.contains("path") && line.contains("..") {
        if let Some(path_val) = extract_quoted_after(line, "path") {
            let resolved = member_dir.join(&path_val);
            if let Ok(canon) = resolved.canonicalize() {
                if let Ok(rel) = canon.strip_prefix(root) {
                    if member_set.contains(rel.to_string_lossy().as_ref()) {
                        return "workspace";
                    }
                }
            }
        }
        return "workspace";
    }
    // `name.workspace = true` — look up in workspace.dependencies to see if it has a path.
    if line.contains("workspace") && line.contains("true") {
        let norm = name.replace('-', "_");
        let is_local = ws_dep_info
            .get(name)
            .or_else(|| ws_dep_info.get(&norm))
            .map(|p| p.is_some())
            .unwrap_or(false);
        if is_local {
            return "workspace";
        }
        return "external";
    }
    "external"
}

fn resolve_member_path(
    name: &str,
    line: &str,
    root: &Path,
    member_set: &HashSet<String>,
    ws_dep_info: &HashMap<String, Option<String>>,
) -> String {
    // Direct path dep: try to match the dep's last path segment against members.
    if let Some(path_val) = extract_quoted_after(line, "path") {
        let last = last_segment(&path_val).unwrap_or_else(|| name.to_owned());
        if let Some(m) = member_by_suffix(member_set, &last) {
            return m.clone();
        }
    }

    // workspace = true: resolve through workspace.dependencies path.
    if let Some(ws_path) = lookup_ws_dep(ws_dep_info, name) {
        // Exact match against a member directory.
        if let Some(m) = member_set.get(ws_path) {
            return m.clone();
        }
        // Match the last segment of the workspace path.
        let last = last_segment(ws_path).unwrap_or_else(|| name.to_owned());
        if let Some(m) = member_by_suffix(member_set, &last) {
            return m.clone();
        }
        // Canonicalise root.join(ws_path) and check set membership.
        if let Ok(canon) = root.join(ws_path).canonicalize() {
            if let Ok(rel) = canon.strip_prefix(root) {
                let rel_str = rel.to_string_lossy().to_string();
                if member_set.contains(&rel_str) {
                    return rel_str;
                }
            }
        }
    }

    // Fallback: match the dependency name against each member's last path segment.
    let norm_dash = name.replace('_', "-");
    for m in member_set {
        if last_segment(m)
            .map(|last| last == name || last == norm_dash)
            .unwrap_or(false)
        {
            return m.clone();
        }
    }
    name.to_owned()
}

/// Returns the final path segment of `path` (e.g. "crates/core" -> "core").
fn last_segment(path: &str) -> Option<String> {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
}

/// Finds the first workspace member whose path ends with `suffix`.
fn member_by_suffix<'a>(member_set: &'a HashSet<String>, suffix: &str) -> Option<&'a String> {
    member_set.iter().find(|m| m.ends_with(suffix))
}

/// Looks up a dependency in `[workspace.dependencies]`, trying hyphen/underscore
/// spelling variants. Returns the workspace dep's path when it was a local path dep.
fn lookup_ws_dep<'a>(
    ws_dep_info: &'a HashMap<String, Option<String>>,
    name: &str,
) -> Option<&'a str> {
    let norm_dash = name.replace('_', "-");
    let norm_under = name.replace('-', "_");
    ws_dep_info
        .get(name)
        .or_else(|| ws_dep_info.get(&norm_dash))
        .or_else(|| ws_dep_info.get(&norm_under))
        .and_then(|p| p.as_deref())
}

fn extract_quoted_after(s: &str, key: &str) -> Option<String> {
    let idx = s.find(key)?;
    let rest = &s[idx + key.len()..];
    let q = rest.find('"')?;
    let after = &rest[q + 1..];
    let end = after.find('"')?;
    Some(after[..end].to_owned())
}

// ---------------------------------------------------------------------------
// Go (go.mod)
// ---------------------------------------------------------------------------

fn go_edges(root: &Path, include_external: bool) -> Vec<PkgEdge> {
    let mut edges = Vec::new();

    // Local modules: module path → directory relative to root.
    let module_dirs: HashMap<String, String> = find_files(root, "go.mod")
        .iter()
        .filter_map(|f| Some((parse_go_module_name(f)?, manifest_dir(root, f))))
        .collect();

    for (from_module, from) in &module_dirs {
        let Ok(content) = std::fs::read_to_string(root.join(from).join("go.mod")) else {
            continue;
        };
        let replace_locals = parse_go_replaces(&content);

        for (dep, _version) in parse_go_requires(&content) {
            if dep == *from_module {
                continue;
            }
            if let Some(dir) = module_dirs.get(&dep) {
                edges.push(PkgEdge {
                    from: from.clone(),
                    to: dir.clone(),
                    kind: "workspace",
                });
            } else if replace_locals.contains(&dep) {
                edges.push(PkgEdge {
                    from: from.clone(),
                    to: dep,
                    kind: "workspace",
                });
            } else if include_external {
                edges.push(PkgEdge {
                    from: from.clone(),
                    to: dep,
                    kind: "external",
                });
            }
        }
    }
    edges.sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));
    edges
}

fn parse_go_module_name(gomod: &Path) -> Option<String> {
    let content = std::fs::read_to_string(gomod).ok()?;
    for line in content.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("module ") {
            return Some(rest.trim().to_owned());
        }
    }
    None
}

fn parse_go_requires(content: &str) -> Vec<(String, String)> {
    let mut reqs = Vec::new();
    let mut in_block = false;
    for line in content.lines() {
        let t = line.trim();
        if t.starts_with("require (") || t == "require (" {
            in_block = true;
            continue;
        }
        if t == ")" {
            in_block = false;
            continue;
        }
        if in_block {
            if t.starts_with("//") || t.is_empty() {
                continue;
            }
            let parts: Vec<&str> = t.split_whitespace().collect();
            if parts.len() >= 2 {
                reqs.push((parts[0].to_owned(), parts[1].to_owned()));
            }
        } else if let Some(rest) = t.strip_prefix("require ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 2 && !parts[0].starts_with('(') {
                reqs.push((parts[0].to_owned(), parts[1].to_owned()));
            }
        }
    }
    reqs
}

fn parse_go_replaces(content: &str) -> HashSet<String> {
    let mut locals = HashSet::new();
    for line in content.lines() {
        let t = line.trim();
        if t.starts_with("replace ") && t.contains("=>") {
            if let Some(arrow) = t.find("=>") {
                let rhs = t[arrow + 2..].trim();
                // Local replace: rhs starts with . or /
                if rhs.starts_with('.') || rhs.starts_with('/') {
                    let parts: Vec<&str> = t["replace ".len()..arrow].split_whitespace().collect();
                    if let Some(name) = parts.first() {
                        locals.insert(name.to_string());
                    }
                }
            }
        }
    }
    locals
}

// ---------------------------------------------------------------------------
// Node / npm (package.json)
// ---------------------------------------------------------------------------

fn node_edges(root: &Path, include_external: bool) -> Vec<PkgEdge> {
    let mut edges = Vec::new();
    let pkg_files = find_files(root, "package.json");
    if pkg_files.is_empty() {
        return edges;
    }

    // Collect workspace package names
    let mut workspace_names: HashMap<String, String> = HashMap::new(); // name → rel_path
    for f in &pkg_files {
        if let Ok(content) = std::fs::read_to_string(f) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(name) = v["name"].as_str() {
                    let rel = manifest_dir(root, f);
                    workspace_names.insert(name.to_owned(), rel);
                }
            }
        }
    }

    for f in &pkg_files {
        let content = match std::fs::read_to_string(f) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let v: serde_json::Value = match serde_json::from_str(&content) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let from_name = v["name"].as_str().unwrap_or("").to_owned();
        let from = manifest_dir(root, f);
        if from_name.is_empty() {
            continue;
        }

        for (dep_name, _) in v["dependencies"].as_object().into_iter().flatten() {
            let is_workspace = workspace_names.contains_key(dep_name.as_str());
            if is_workspace {
                let to = workspace_names[dep_name.as_str()].clone();
                edges.push(PkgEdge {
                    from: from.clone(),
                    to,
                    kind: "workspace",
                });
            } else if include_external {
                edges.push(PkgEdge {
                    from: from.clone(),
                    to: dep_name.clone(),
                    kind: "external",
                });
            }
        }
        for (dep_name, _) in v["devDependencies"].as_object().into_iter().flatten() {
            let is_workspace = workspace_names.contains_key(dep_name.as_str());
            if is_workspace {
                let to = workspace_names[dep_name.as_str()].clone();
                edges.push(PkgEdge {
                    from: from.clone(),
                    to,
                    kind: "workspace",
                });
            } else if include_external {
                edges.push(PkgEdge {
                    from: from.clone(),
                    to: dep_name.clone(),
                    kind: "dev",
                });
            }
        }
    }
    edges
}

// ---------------------------------------------------------------------------
// Python (pyproject.toml / requirements.txt)
// ---------------------------------------------------------------------------

fn python_edges(root: &Path, include_external: bool) -> Vec<PkgEdge> {
    let mut edges = Vec::new();
    if !include_external {
        return edges;
    }

    // requirements.txt — flat list of external deps only
    for req_file in find_files(root, "requirements.txt") {
        let content = match std::fs::read_to_string(&req_file) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let from = manifest_dir(root, &req_file);
        for line in content.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') || t.starts_with('-') {
                continue;
            }
            // strip version specifiers
            let name = t
                .split(['>', '<', '=', '~', '!'])
                .next()
                .unwrap_or(t)
                .trim();
            if !name.is_empty() {
                edges.push(PkgEdge {
                    from: from.clone(),
                    to: name.to_owned(),
                    kind: "external",
                });
            }
        }
    }
    edges
}

// ---------------------------------------------------------------------------
// Utilities
// ---------------------------------------------------------------------------

/// Directory of manifest `f` relative to `root`; "." for the root itself.
fn manifest_dir(root: &Path, f: &Path) -> String {
    let rel = f
        .strip_prefix(root)
        .map(|p| p.parent().unwrap_or(p).to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    if rel.is_empty() {
        ".".to_owned()
    } else {
        rel
    }
}

fn find_files(root: &Path, name: &str) -> Vec<PathBuf> {
    let mut results = Vec::new();
    find_files_recursive(root, name, &mut results, 0);
    results
}

fn find_files_recursive(dir: &Path, name: &str, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 6 {
        return;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let fname = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        // Skip hidden dirs and common non-source dirs
        if fname.starts_with('.')
            || matches!(
                fname.as_str(),
                "target" | "node_modules" | "vendor" | "__pycache__"
            )
        {
            continue;
        }
        if path.is_dir() {
            find_files_recursive(&path, name, out, depth + 1);
        } else if fname == name {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_single_crate_external_deps() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[package]\nname = \"solo\"\n\n[dependencies]\nserde = \"1\"\n",
        )
        .unwrap();
        assert!(cargo_edges(dir.path(), false).is_empty());
        let edges = cargo_edges(dir.path(), true);
        assert_eq!(edges.len(), 1);
        assert_eq!(
            (edges[0].from.as_str(), edges[0].to.as_str()),
            (".", "serde")
        );
    }
}
