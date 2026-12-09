use regex::Regex;
use skylark_core::rg;
use std::collections::HashSet;
use std::path::Path;

use super::rule::Rule;

#[derive(Clone)]
pub struct Finding {
    pub path: String,
    pub line: u64,
    pub rule: String,
    pub severity: String,
    pub message: String,
    pub match_: String,
}

pub fn check_presence(
    rule: &Rule,
    target: &Path,
    effective_type: Option<&str>,
) -> anyhow::Result<Vec<Finding>> {
    let excl_re = rule.exclude_line.and_then(|p| Regex::new(p).ok());

    let matches =
        rg::search_json(target, rule.pattern, true, effective_type, &[]).unwrap_or_default();

    let mut findings = Vec::new();
    for m in &matches {
        if let Some(re) = &excl_re {
            if re.is_match(&m.text) {
                continue;
            }
        }
        findings.push(Finding {
            path: m.path.to_string_lossy().into_owned(),
            line: m.line,
            rule: rule.id.to_owned(),
            severity: rule.severity.to_owned(),
            message: rule.description.to_owned(),
            match_: m.text.trim().chars().take(120).collect(),
        });
    }
    Ok(findings)
}

pub fn check_absence(
    rule: &Rule,
    target: &Path,
    effective_type: Option<&str>,
) -> anyhow::Result<Vec<Finding>> {
    let guarded: Option<HashSet<String>> = rule.requires.map(|req| {
        rg::search_json(target, req, true, effective_type, &[])
            .unwrap_or_default()
            .into_iter()
            .map(|m| m.path.to_string_lossy().into_owned())
            .collect()
    });

    let has_pattern: HashSet<String> =
        rg::search_json(target, rule.pattern, true, effective_type, &[])
            .unwrap_or_default()
            .into_iter()
            .map(|m| m.path.to_string_lossy().into_owned())
            .collect();

    let all_files = rg::files(target, effective_type, &[]).unwrap_or_default();

    let mut findings = Vec::new();
    for f in &all_files {
        let path_str = f.to_string_lossy().into_owned();
        if let Some(ref g) = guarded {
            if !g.contains(&path_str) {
                continue;
            }
        }
        if has_pattern.contains(&path_str) {
            continue;
        }

        findings.push(Finding {
            path: path_str,
            line: 1,
            rule: rule.id.to_owned(),
            severity: rule.severity.to_owned(),
            message: rule.description.to_owned(),
            match_: String::new(),
        });
    }
    Ok(findings)
}
