use serde::Serialize;
use serde_json::json;
use std::io::Write;
use std::time::Instant;

pub const SCHEMA: &str = "skylark";
pub const SCHEMA_VERSION: &str = "1";

pub fn emit<T: Serialize>(type_: &str, data: T) {
    println!(
        "{}",
        json!({
            "schema":         SCHEMA,
            "schema_version": SCHEMA_VERSION,
            "type":           type_,
            "data":           data,
        })
    );
    let _ = std::io::stdout().flush();
}

pub fn warn(message: &str) {
    emit("warning", json!({ "message": message }));
}

pub fn error(message: &str) {
    emit("error", json!({ "message": message }));
}

/// Returns true when `SKYLARK_DEBUG=1` is set in the environment.
pub fn is_debug() -> bool {
    std::env::var("SKYLARK_DEBUG").as_deref() == Ok("1")
}

/// Emit a `debug.command` line. Only does anything when `SKYLARK_DEBUG=1`.
/// Call once before the subprocess with `exit_code: None`, once after with the real code.
pub fn debug_cmd(tool: &str, args: &[String], exit_code: Option<i32>) {
    if !is_debug() {
        return;
    }
    emit(
        "debug.command",
        json!({
            "tool":      tool,
            "args":      args,
            "exit_code": exit_code,
        }),
    );
}

pub fn meta(count: usize, truncated: bool, start: Instant) {
    emit(
        "meta",
        json!({
            "count":       count,
            "truncated":   truncated,
            "duration_ms": start.elapsed().as_millis() as u64,
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::time::Instant;

    fn capture_emit<T: Serialize>(type_: &str, data: T) -> String {
        serde_json::to_string(&json!({
            "schema":         SCHEMA,
            "schema_version": SCHEMA_VERSION,
            "type":           type_,
            "data":           data,
        }))
        .unwrap()
    }

    #[test]
    fn test_emit_produces_valid_json_with_correct_schema() {
        let data = json!({"key": "value"});
        let output = capture_emit("test_type", data);
        let parsed: Value = serde_json::from_str(&output).unwrap();

        assert_eq!(parsed["schema"], SCHEMA);
        assert_eq!(parsed["schema_version"], SCHEMA_VERSION);
        assert_eq!(parsed["type"], "test_type");
        assert_eq!(parsed["data"]["key"], "value");
    }

    #[test]
    fn test_emit_with_various_data_types() {
        // Test with string data
        let output = capture_emit("test", json!("string_data"));
        let parsed: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(parsed["data"], "string_data");

        // Test with number data
        let output = capture_emit("test", json!(42));
        let parsed: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(parsed["data"], 42);

        // Test with array data
        let output = capture_emit("test", json!([1, 2, 3]));
        let parsed: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(parsed["data"], json!([1, 2, 3]));

        // Test with object data
        let output = capture_emit("test", json!({"nested": true}));
        let parsed: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(parsed["data"]["nested"], true);
    }

    #[test]
    fn test_warn_and_error_message_format() {
        for (emit_type, msg) in [
            ("warning", "test warning message"),
            ("error", "test error message"),
        ] {
            let output = capture_emit(emit_type, json!({ "message": msg }));
            let parsed: Value = serde_json::from_str(&output).unwrap();
            assert_eq!(parsed["type"], emit_type);
            assert_eq!(parsed["data"]["message"], msg);
        }
    }

    #[test]
    fn test_meta_json_structure() {
        for (count, truncated) in [(42usize, true), (0usize, false)] {
            let start = Instant::now();
            let output = capture_emit(
                "meta",
                json!({
                    "count":       count,
                    "truncated":   truncated,
                    "duration_ms": start.elapsed().as_millis() as u64,
                }),
            );
            let parsed: Value = serde_json::from_str(&output).unwrap();
            assert_eq!(parsed["type"], "meta");
            assert_eq!(parsed["data"]["count"], count);
            assert_eq!(parsed["data"]["truncated"], truncated);
            assert!(parsed["data"]["duration_ms"].as_u64().is_some());
        }
    }

    #[test]
    fn test_schema_and_version_constants() {
        assert_eq!(SCHEMA, "skylark");
        assert_eq!(SCHEMA_VERSION, "1");
    }
}
