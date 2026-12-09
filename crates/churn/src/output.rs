use serde_json::json;
use skylark_core::emit;

use super::record::ChurnRecord;

pub fn emit_churn_record(r: &ChurnRecord) {
    let hl = r
        .half_life_days
        .map(serde_json::Value::from)
        .unwrap_or(serde_json::Value::Null);
    emit::emit(
        "churn.fn",
        json!({
            "path":               r.path,
            "name":               r.name,
            "start_line":         r.start_line,
            "commit_count":       r.commit_count,
            "author_count":       r.author_count,
            "last_modified_days": round2(r.last_modified_days),
            "half_life_days":     hl,
            "top_author":         r.top_author,
        }),
    );
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_round2_whole_number() {
        assert_eq!(round2(42.0), 42.0);
    }

    #[test]
    fn test_round2_two_decimals() {
        assert_eq!(round2(3.14159), 3.14);
    }

    #[test]
    fn test_round2_rounds_up() {
        assert_eq!(round2(2.3456), 2.35);
    }

    #[test]
    fn test_round2_zero() {
        assert_eq!(round2(0.0), 0.0);
    }

    #[test]
    fn test_round2_negative() {
        assert_eq!(round2(-1.567), -1.57);
    }
}
