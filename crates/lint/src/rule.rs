#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Presence,
    Absence,
}

pub struct Rule {
    pub id: &'static str,
    pub severity: &'static str,
    pub file_type: Option<&'static str>,
    pub mode: Mode,
    pub pattern: &'static str,
    pub description: &'static str,
    pub requires: Option<&'static str>,
    pub exclude_line: Option<&'static str>,
}

pub fn rules() -> Vec<Rule> {
    vec![
        Rule {
            id: "sh/no-pipefail",
            severity: "info",
            file_type: Some("sh"),
            mode: Mode::Absence,
            pattern: r"set\s+-[a-zA-Z]*e",
            description: "Shell script missing error-exit mode (set -e / set -euo pipefail)",
            requires: Some(r"^#!"),
            exclude_line: None,
        },
        Rule {
            id: "sh/eval-variable",
            severity: "error",
            file_type: Some("sh"),
            mode: Mode::Presence,
            pattern: r"\beval\b.*[$]",
            description: "eval with variable interpolation — command injection risk",
            requires: None,
            exclude_line: None,
        },
        Rule {
            id: "py/bare-except",
            severity: "warning",
            file_type: Some("py"),
            mode: Mode::Presence,
            pattern: r"^\s*except:\s*$",
            description: "Bare except clause catches BaseException including KeyboardInterrupt",
            requires: None,
            exclude_line: None,
        },
        Rule {
            id: "py/mutable-default",
            severity: "warning",
            file_type: Some("py"),
            mode: Mode::Presence,
            pattern: r"def \w+\([^)]*=\s*[\[{]",
            description: "Mutable default argument — shared state across all calls",
            requires: None,
            exclude_line: None,
        },
        Rule {
            id: "ts/any-type",
            severity: "warning",
            file_type: Some("ts"),
            mode: Mode::Presence,
            pattern: r":\s*any[\s,;>|&)\[\[]",
            description: "Explicit any type defeats TypeScript type safety",
            requires: None,
            exclude_line: None,
        },
        Rule {
            id: "ts/console-log",
            severity: "info",
            file_type: Some("ts"),
            mode: Mode::Presence,
            pattern: r"console\.(log|debug)\(",
            description: "Debug output left in TypeScript source",
            requires: None,
            exclude_line: Some(r"^\s*//"),
        },
        Rule {
            id: "js/console-log",
            severity: "info",
            file_type: Some("js"),
            mode: Mode::Presence,
            pattern: r"console\.(log|debug)\(",
            description: "Debug output left in JavaScript source",
            requires: None,
            exclude_line: Some(r"^\s*//"),
        },
        Rule {
            id: "go/panic",
            severity: "warning",
            file_type: Some("go"),
            mode: Mode::Presence,
            pattern: r"^\s*panic\(",
            description: "panic() aborts the process; prefer error returns",
            requires: None,
            exclude_line: None,
        },
        Rule {
            id: "rust/unwrap",
            severity: "warning",
            file_type: Some("rust"),
            mode: Mode::Presence,
            pattern: r"\.unwrap\(\)",
            description: "unwrap() panics on None/Err — use ? or explicit handling",
            requires: None,
            exclude_line: None,
        },
        Rule {
            id: "generic/fixme",
            severity: "info",
            file_type: None,
            mode: Mode::Presence,
            pattern: r"\bFIXME\b",
            description: "FIXME marker — known unfixed issue",
            requires: None,
            exclude_line: None,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rules_patterns_compile() {
        for r in rules() {
            assert!(
                regex::Regex::new(r.pattern).is_ok(),
                "rule {} has invalid pattern",
                r.id
            );
            if let Some(req) = r.requires {
                assert!(
                    regex::Regex::new(req).is_ok(),
                    "rule {} has invalid requires pattern",
                    r.id
                );
            }
            if let Some(excl) = r.exclude_line {
                assert!(
                    regex::Regex::new(excl).is_ok(),
                    "rule {} has invalid exclude_line pattern",
                    r.id
                );
            }
        }
    }

    #[test]
    fn test_rules_have_unique_ids() {
        let ids: std::collections::HashSet<&str> = rules().iter().map(|r| r.id).collect();
        assert_eq!(ids.len(), rules().len());
    }

    #[test]
    fn test_rules_all_severities_valid() {
        let valid = ["error", "warning", "info"];
        for r in rules() {
            assert!(
                valid.contains(&r.severity),
                "rule {} has invalid severity",
                r.id
            );
        }
    }

    #[test]
    fn test_mode_presence_has_requires_none() {
        for r in rules() {
            if r.mode == Mode::Presence {
                assert!(
                    r.requires.is_none(),
                    "presence rule {} should not have requires",
                    r.id
                );
            }
        }
    }
}
