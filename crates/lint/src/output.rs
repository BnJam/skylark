use serde_json::json;
use skylark_core::emit;
use std::collections::{HashMap, HashSet};

use super::check::Finding;

pub fn sort_and_emit(all_findings: &[Finding], limit: usize) {
    let mut sorted = all_findings.to_vec();
    sort_findings(&mut sorted);

    for f in sorted.iter().take(limit) {
        emit::emit(
            "lint.finding",
            json!({
                "path":     f.path,
                "line":     f.line,
                "rule":     f.rule,
                "severity": f.severity,
                "message":  f.message,
                "match":    f.match_,
            }),
        );
    }

    if !all_findings.is_empty() {
        let summary = aggregate_findings(all_findings);
        emit::emit(
            "lint.summary",
            json!({
                "total": summary.total,
                "by_severity": {
                    "error":   summary.by_severity_error,
                    "warning": summary.by_severity_warning,
                    "info":    summary.by_severity_info,
                },
                "by_rule":             summary.by_rule,
                "files_with_findings":  summary.files_with_findings,
            }),
        );
    }
}

/// Order findings by severity (error < warning < info), then path, then line.
pub fn sort_findings(findings: &mut [Finding]) {
    let sev = |s: &str| match s {
        "error" => 0,
        "warning" => 1,
        _ => 2,
    };
    findings.sort_by(|a, b| {
        (sev(&a.severity), &a.path, a.line).cmp(&(sev(&b.severity), &b.path, b.line))
    });
}

/// Aggregated counts backing the `lint.summary` record.
pub struct FindingsSummary {
    pub total: usize,
    pub by_severity_error: usize,
    pub by_severity_warning: usize,
    pub by_severity_info: usize,
    pub by_rule: HashMap<String, usize>,
    pub files_with_findings: usize,
}

/// Build summary counts from findings (no side effects).
pub fn aggregate_findings(findings: &[Finding]) -> FindingsSummary {
    let mut by_sev: HashMap<&str, usize> = HashMap::new();
    let mut by_rule: HashMap<String, usize> = HashMap::new();
    let mut files: HashSet<String> = HashSet::new();
    for f in findings {
        *by_sev.entry(&f.severity).or_insert(0) += 1;
        *by_rule.entry(f.rule.clone()).or_insert(0) += 1;
        files.insert(f.path.clone());
    }
    FindingsSummary {
        total: findings.len(),
        by_severity_error: by_sev.get("error").copied().unwrap_or(0),
        by_severity_warning: by_sev.get("warning").copied().unwrap_or(0),
        by_severity_info: by_sev.get("info").copied().unwrap_or(0),
        by_rule,
        files_with_findings: files.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(path: &str, line: u64, rule: &str, severity: &str) -> Finding {
        Finding {
            path: path.to_owned(),
            line,
            rule: rule.to_owned(),
            severity: severity.to_owned(),
            message: format!("{severity} finding"),
            match_: format!("{rule} match"),
        }
    }

    fn sev_chain(sorted: &[Finding]) -> Vec<String> {
        sorted.iter().map(|f| f.severity.clone()).collect()
    }

    #[test]
    fn test_sort_orders_by_severity_first() {
        let mut findings = vec![
            finding("a.rs", 5, "rule_A", "warning"),
            finding("b.rs", 1, "rule_B", "error"),
            finding("c.rs", 9, "rule_C", "info"),
        ];
        sort_findings(&mut findings);
        assert_eq!(
            sev_chain(&findings),
            vec!["error".to_string(), "warning".into(), "info".into()]
        );
    }

    #[test]
    fn test_sort_breaks_ties_by_path_then_line() {
        let mut findings = vec![
            finding("z.rs", 10, "r", "error"),
            finding("a.rs", 20, "r", "error"),
            finding("a.rs", 5, "r", "error"),
        ];
        sort_findings(&mut findings);
        let ordered: Vec<(String, u64)> =
            findings.iter().map(|f| (f.path.clone(), f.line)).collect();
        assert_eq!(
            ordered,
            vec![
                ("a.rs".to_string(), 5),
                ("a.rs".to_string(), 20),
                ("z.rs".to_string(), 10),
            ]
        );
    }

    #[test]
    fn test_sort_unknown_severity_falls_into_info_bucket() {
        let mut findings = vec![
            finding("a.rs", 1, "r", "error"),
            finding("b.rs", 1, "r", "weird-severity"),
        ];
        sort_findings(&mut findings);
        assert_eq!(
            sev_chain(&findings),
            vec!["error".to_string(), "weird-severity".into()]
        );
    }

    #[test]
    fn test_aggregate_counts_severity_rule_and_files() {
        let findings = vec![
            finding("a.rs", 1, "R1", "error"),
            finding("a.rs", 2, "R1", "error"),
            finding("a.rs", 9, "R2", "warning"),
            finding("b.rs", 1, "R2", "info"),
        ];
        let s = aggregate_findings(&findings);
        assert_eq!(s.total, 4);
        assert_eq!(s.by_severity_error, 2);
        assert_eq!(s.by_severity_warning, 1);
        assert_eq!(s.by_severity_info, 1);
        assert_eq!(s.by_rule.get("R1"), Some(&2));
        assert_eq!(s.by_rule.get("R2"), Some(&2));
        assert_eq!(s.files_with_findings, 2);
    }

    #[test]
    fn test_aggregate_empty_input_is_zero_everywhere() {
        let s = aggregate_findings(&[]);
        assert_eq!(s.total, 0);
        assert_eq!(s.by_severity_error, 0);
        assert_eq!(s.by_severity_warning, 0);
        assert_eq!(s.by_severity_info, 0);
        assert!(s.by_rule.is_empty());
        assert_eq!(s.files_with_findings, 0);
    }

    #[test]
    fn test_aggregate_unknown_severity_not_counted_in_sev_buckets() {
        // Only "error"/"warning"/"info" get recounted in `by_severity_*` keys; the
        // original emit JSON only surfaced those three buckets explicitly.
        let findings = vec![finding("a.rs", 1, "R", "weird-sev")];
        let s = aggregate_findings(&findings);
        assert_eq!(s.total, 1);
        assert_eq!(s.by_severity_error, 0);
        assert_eq!(s.by_severity_warning, 0);
        assert_eq!(s.by_severity_info, 0);
        assert_eq!(s.by_rule.get("R"), Some(&1));
        assert_eq!(s.files_with_findings, 1);
    }
}
