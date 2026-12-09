use skylark_core::ts;
use std::collections::{HashMap, HashSet};

use super::blame::LineBlame;

pub struct ChurnRecord {
    pub path: String,
    pub name: String,
    pub start_line: usize,
    pub commit_count: usize,
    pub author_count: usize,
    pub last_modified_days: f64,
    pub half_life_days: Option<f64>,
    pub top_author: String,
}

pub fn compute_fn_metrics(
    sym: &ts::TsSymbol,
    line_data: &[LineBlame],
    file_path: &str,
    min_commits: usize,
) -> Option<ChurnRecord> {
    if sym.kind != "function" && sym.kind != "method" {
        return None;
    }

    let fn_lines: Vec<&LineBlame> = line_data
        .iter()
        .filter(|l| l.line_no >= sym.start_line && l.line_no <= sym.end_line)
        .collect();

    if fn_lines.is_empty() {
        return None;
    }

    let commits: HashSet<&str> = fn_lines.iter().map(|l| l.commit.as_str()).collect();
    let commit_count = commits.len();
    if commit_count < min_commits {
        return None;
    }

    let mut author_counts: HashMap<&str, usize> = HashMap::new();
    for l in &fn_lines {
        *author_counts.entry(l.author.as_str()).or_insert(0) += 1;
    }
    let author_count = author_counts.len();
    let top_author = author_counts
        .iter()
        .max_by_key(|(_, &c)| c)
        .map(|(&a, _)| a)
        .unwrap_or("");

    let last_modified_days = fn_lines.iter().map(|l| l.age_days).fold(f64::MAX, f64::min);
    let last_modified_days = if last_modified_days == f64::MAX {
        0.0
    } else {
        last_modified_days
    };

    let ages: Vec<f64> = fn_lines.iter().map(|l| l.age_days).collect();
    let half_life_days = if ages.len() >= 5 {
        let mean = ages.iter().sum::<f64>() / ages.len() as f64;
        if mean > 0.0 {
            Some(std::f64::consts::LN_2 * mean)
        } else {
            None
        }
    } else {
        None
    };

    Some(ChurnRecord {
        path: file_path.to_owned(),
        name: sym.name.clone(),
        start_line: sym.start_line,
        commit_count,
        author_count,
        last_modified_days,
        half_life_days,
        top_author: top_author.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use skylark_core::ts::TsSymbol;

    fn blame(line_no: usize, commit: &str, author: &str, age_days: f64) -> LineBlame {
        LineBlame {
            line_no,
            commit: commit.to_owned(),
            author: author.to_owned(),
            age_days,
        }
    }

    fn sym(name: &str, kind: &str, start: usize, end: usize) -> TsSymbol {
        TsSymbol {
            path: "lib.rs".to_owned(),
            name: name.to_owned(),
            kind: kind.to_owned(),
            start_line: start,
            end_line: end,
            signature: None,
        }
    }

    #[test]
    fn test_compute_fn_metrics_wrong_kind() {
        let s = sym("Config", "struct", 1, 5);
        let result = compute_fn_metrics(&s, &[], "lib.rs", 1);
        assert!(result.is_none());
    }

    #[test]
    fn test_compute_fn_metrics_no_lines() {
        let s = sym("foo", "function", 1, 5);
        let result = compute_fn_metrics(&s, &[], "lib.rs", 1);
        assert!(result.is_none());
    }

    #[test]
    fn test_compute_fn_metrics_below_min_commits() {
        let s = sym("foo", "function", 1, 3);
        let lines = vec![
            blame(1, "a1", "alice", 10.0),
            blame(2, "a1", "alice", 10.0),
            blame(3, "a1", "alice", 10.0),
        ];
        let result = compute_fn_metrics(&s, &lines, "lib.rs", 2);
        assert!(result.is_none());
    }

    #[test]
    fn test_compute_fn_metrics_basic() {
        let s = sym("foo", "function", 1, 3);
        let lines = vec![
            blame(1, "a1", "alice", 100.0),
            blame(2, "a1", "alice", 100.0),
            blame(3, "a2", "bob", 50.0),
        ];
        let result = compute_fn_metrics(&s, &lines, "lib.rs", 1).unwrap();
        assert_eq!(result.name, "foo");
        assert_eq!(result.commit_count, 2);
        assert_eq!(result.author_count, 2);
        assert!(result.top_author == "alice" || result.top_author == "bob");
    }

    #[test]
    fn test_compute_fn_metrics_half_life_null_when_few_lines() {
        let s = sym("foo", "function", 1, 2);
        let lines = vec![blame(1, "a1", "alice", 10.0), blame(2, "a1", "alice", 10.0)];
        let result = compute_fn_metrics(&s, &lines, "lib.rs", 1).unwrap();
        assert!(result.half_life_days.is_none());
    }

    #[test]
    fn test_compute_fn_metrics_half_life_computed() {
        let s = sym("foo", "function", 1, 5);
        let lines = vec![
            blame(1, "a1", "alice", 100.0),
            blame(2, "a1", "alice", 100.0),
            blame(3, "a1", "alice", 100.0),
            blame(4, "a1", "alice", 100.0),
            blame(5, "a2", "bob", 50.0),
        ];
        let result = compute_fn_metrics(&s, &lines, "lib.rs", 1).unwrap();
        assert!(result.half_life_days.is_some());
        let hl = result.half_life_days.unwrap();
        assert!(hl > 0.0);
        assert!(hl < 100.0);
    }

    #[test]
    fn test_compute_fn_metrics_last_modified() {
        let s = sym("foo", "function", 1, 2);
        let lines = vec![blame(1, "a1", "alice", 100.0), blame(2, "a2", "bob", 5.0)];
        let result = compute_fn_metrics(&s, &lines, "lib.rs", 1).unwrap();
        assert_eq!(result.last_modified_days, 5.0);
    }

    #[test]
    fn test_compute_fn_metrics_method_kind() {
        let s = sym("handle", "method", 1, 2);
        let lines = vec![blame(1, "a1", "alice", 10.0), blame(2, "a1", "alice", 10.0)];
        let result = compute_fn_metrics(&s, &lines, "lib.rs", 1);
        assert!(result.is_some());
    }
}
