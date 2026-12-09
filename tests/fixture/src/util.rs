use crate::transform;
use std::collections::HashMap;

/// Sums positive values — near-duplicate of calculate in lib.rs.
pub fn sum_positive(values: &[i64]) -> i64 {
    let mut total = 0i64;
    for &v in values {
        if v > 0 {
            total += v;
        }
    }
    total
}

/// Processes a batch: transforms each element then returns the sum of positives.
pub fn process_batch(values: &[i64]) -> i64 {
    let transformed: Vec<i64> = values.iter().map(|&v| transform(v)).collect();
    sum_positive(&transformed)
}

/// Counts occurrences of each element.
pub fn count_elements(items: &[&str]) -> HashMap<String, usize> {
    let mut map = HashMap::new();
    for &item in items {
        *map.entry(item.to_string()).or_insert(0) += 1;
    }
    map
}
