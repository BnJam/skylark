use std::collections::HashMap;

/// Calculates the sum of positive values in a list.
pub fn calculate(values: &[i64]) -> i64 {
    let mut total = 0i64;
    for &v in values {
        if v > 0 {
            total += v;
        }
    }
    total
}

/// Transforms a value by doubling it if even, otherwise tripling it.
pub fn transform(x: i64) -> i64 {
    if x % 2 == 0 {
        x * 2
    } else {
        x * 3
    }
}

/// Processes all values: transforms each then sums the results.
pub fn process_all(values: &[i64]) -> i64 {
    let transformed: Vec<i64> = values.iter().map(|&v| transform(v)).collect();
    calculate(&transformed)
}

/// Builds a frequency map from a slice of strings.
pub fn frequency_map(words: &[&str]) -> HashMap<String, usize> {
    let mut map = HashMap::new();
    for &w in words {
        *map.entry(w.to_string()).or_insert(0) += 1;
    }
    map
}
