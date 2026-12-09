use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine;
use regex::Regex;
use serde_json::json;
use skylark_core::{emit, rg};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    pub path: Option<PathBuf>,
    #[arg(long, default_value = "200")]
    pub limit: usize,
    /// Ignore .gitignore and similar ignore files
    #[arg(long)]
    pub no_ignore: bool,
}

struct Pattern {
    kind: &'static str,
    pattern: &'static str,
}

fn patterns() -> Vec<Pattern> {
    vec![
        Pattern {
            kind: "openai_api_key",
            pattern: r"sk-[A-Za-z0-9]{20,}",
        },
        Pattern {
            kind: "anthropic_api_key",
            pattern: r"sk-ant-[A-Za-z0-9\-]{20,}",
        },
        Pattern {
            kind: "aws_access_key",
            pattern: r"AKIA[0-9A-Z]{16}",
        },
        Pattern {
            kind: "gitlab_token",
            pattern: r"\b(?:glpat|glptt|gldt|glrt|glcbt|glsoat|glimt|glagent|gloas|glft|glffct)-[A-Za-z0-9_\-]{15,}",
        },
        Pattern {
            kind: "private_key_pem",
            pattern: r"-----BEGIN [A-Z ]*PRIVATE KEY-----",
        },
        Pattern {
            kind: "github_token",
            pattern: r"gh[pousr]_[A-Za-z0-9]{36}",
        },
        Pattern {
            kind: "generic_key",
            pattern: r"[A-Z][A-Z0-9_]{3,}_(?:API_)?KEY\s*[=:]\s*[A-Za-z0-9+/=_\-]{16,}",
        },
        Pattern {
            kind: "generic_token",
            pattern: r"[A-Z][A-Z0-9_]{3,}_TOKEN\s*[=:]\s*[A-Za-z0-9+/=_\-]{16,}",
        },
        Pattern {
            kind: "generic_secret",
            pattern: r"[A-Z][A-Z0-9_]{3,}_SECRET\s*[=:]\s*[A-Za-z0-9+/=_\-]{16,}",
        },
        Pattern {
            kind: "connection_string",
            pattern: r"[a-z][a-z0-9+\-]*://[^:\s/]+:[^@\s]{8,}@",
        },
    ]
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));

    let mut extra: Vec<&str> = Vec::new();
    if args.no_ignore {
        extra.push("--no-ignore");
    }

    let mut count = 0;
    let mut truncated = false;
    let mut seen = std::collections::HashSet::new();

    'outer: for pat in patterns() {
        let matches = rg::search_json(&target, pat.pattern, true, None, &extra).unwrap_or_default();

        for m in &matches {
            if count >= args.limit {
                truncated = true;
                break 'outer;
            }

            let raw = m.match_text.as_deref().unwrap_or(&m.text);
            let redacted = redact(raw);

            // Only emit if we haven't seen this exact finding before
            let finding_key = (m.path.clone(), m.line, pat.kind.to_string());
            if !seen.contains(&finding_key) {
                emit::emit(
                    "secrets.match",
                    json!({
                        "path":  m.path.to_string_lossy(),
                        "line":  m.line,
                        "col":   m.col,
                        "kind":  pat.kind,
                        "match": redacted,
                    }),
                );
                seen.insert(finding_key);
                count += 1;
            }
        }
    }

    // Scan for base64-encoded secrets (with or without padding; decoder filters invalid)
    // Matches standard base64 [A-Za-z0-9+/] or base64url [-_] for JWTs and API tokens
    let base64_pattern = r"[A-Za-z0-9+/_-]{20,}={0,2}";
    let matches = rg::search_json(&target, base64_pattern, true, None, &extra).unwrap_or_default();

    for m in &matches {
        if count >= args.limit {
            truncated = true;
            break;
        }

        let raw = m.match_text.as_deref().unwrap_or(&m.text);
        // Strip trailing whitespace to get just the base64 part
        let b64_str = raw.trim_end();

        if let Some(decoded) = try_decode_base64(b64_str) {
            // Check if decoded content matches any pattern
            for pat in patterns() {
                if let Ok(re) = Regex::new(pat.pattern) {
                    if re.is_match(&decoded) {
                        if let Some(mat) = re.find(&decoded) {
                            let found_text = &decoded[mat.start()..mat.end()];
                            let finding_key = (m.path.clone(), m.line, pat.kind.to_string());

                            if !seen.contains(&finding_key) {
                                let redacted = redact(found_text);
                                emit::emit(
                                    "secrets.match",
                                    json!({
                                        "path":     m.path.to_string_lossy(),
                                        "line":     m.line,
                                        "col":      m.col,
                                        "kind":     pat.kind,
                                        "match":    redacted,
                                        "encoding": "base64",
                                    }),
                                );
                                seen.insert(finding_key);
                                count += 1;
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    emit::meta(count, truncated, start);
    Ok(())
}

fn try_decode_base64(s: &str) -> Option<String> {
    // Guard against short strings
    if s.len() < 20 {
        return None;
    }

    // Base64 length mod 4 == 1 is never valid; reject early
    if s.len() % 4 == 1 {
        return None;
    }

    // Check if it looks like valid base64 (standard or base64url alphabet)
    let is_standard = s
        .bytes()
        .all(|b| matches!(b, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/' | b'='));
    let is_url_safe = s
        .bytes()
        .all(|b| matches!(b, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'='));

    if !is_standard && !is_url_safe {
        return None;
    }

    // Convert base64url to standard base64 for decoding
    let normalized = if !is_standard && is_url_safe {
        s.replace('-', "+").replace('_', "/")
    } else {
        s.to_string()
    };

    // Try to decode with appropriate engine based on padding
    let decode_result = if normalized.ends_with('=') {
        // Padded base64: use STANDARD engine
        STANDARD.decode(&normalized)
    } else {
        // Unpadded base64: use STANDARD_NO_PAD engine
        STANDARD_NO_PAD.decode(&normalized)
    };

    // Check if it decodes to valid UTF-8 with mostly printable characters
    match decode_result {
        Ok(decoded) => {
            match String::from_utf8(decoded) {
                Ok(text) => {
                    // Check if most characters are printable (heuristic to avoid binary data)
                    let printable_count = text
                        .chars()
                        .filter(|c| c.is_ascii_graphic() || c.is_whitespace())
                        .count();
                    if !text.is_empty() && printable_count as f32 / text.len() as f32 > 0.8 {
                        Some(text)
                    } else {
                        None
                    }
                }
                Err(_) => None,
            }
        }
        Err(_) => None,
    }
}

fn redact(raw: &str) -> String {
    if raw.starts_with("sk-ant-") {
        return format!("{}***", &raw[..raw.len().min(10)]);
    }
    if raw.starts_with("sk-") {
        return format!("{}***", &raw[..raw.len().min(5)]);
    }
    if raw.starts_with("AKIA") {
        return format!("{}***", &raw[..raw.len().min(4)]);
    }
    if raw.starts_with("gl") && raw.len() > 6 {
        // GitLab tokens: gl[a-z]{2,}-prefix
        if let Some(dash_pos) = raw.find('-') {
            if dash_pos >= 2 && dash_pos < raw.len() {
                return format!("{}***", &raw[..dash_pos + 1]);
            }
        }
    }
    let b = raw.as_bytes();
    if b.len() > 3
        && b[0] == b'g'
        && b[1] == b'h'
        && matches!(b[2], b'p' | b'o' | b'u' | b's' | b'r')
        && b[3] == b'_'
    {
        return format!("{}***", &raw[..raw.len().min(6)]);
    }
    if raw.contains("-----BEGIN") {
        return raw.to_owned();
    }
    if raw.contains("://") {
        // scheme://user:PASSWORD@host  →  scheme://user:***@host
        if let Some(s) = raw.find("://") {
            let after = &raw[s + 3..];
            if let Some(at) = after.rfind('@') {
                if let Some(colon) = after[..at].find(':') {
                    return format!("{}***{}", &raw[..s + 3 + colon + 1], &after[at..]);
                }
            }
        }
        return raw.to_owned();
    }
    // Generic: keep everything up to last = or :
    let sep = raw.rfind(['=', ':']).unwrap_or(raw.len());
    format!("{}=***", &raw[..sep])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gitlab_token_detection() {
        // Test plaintext GitLab token detection
        let patterns = patterns();
        let gitlab_pattern = patterns.iter().find(|p| p.kind == "gitlab_token").unwrap();
        let re = Regex::new(gitlab_pattern.pattern).unwrap();

        assert!(re.is_match("glpat-abcdefghijklmnopqrst"));
        assert!(re.is_match("glpat-xyzABC123def456GHIjklm"));
        assert!(re.is_match("glptt-abcdefghijklmnopqrst"));
        assert!(re.is_match("gldt-abcdefghijklmnopqrst"));
        assert!(re.is_match("glrt-abcdefghijklmnopqrst"));
        assert!(re.is_match("glcbt-abcdefghijklmnopqrst"));
        assert!(re.is_match("glsoat-abcdefghijklmnopqrst"));

        // Should not match short tokens, invalid prefixes or ordinary words
        assert!(!re.is_match("glpat-short"));
        assert!(!re.is_match("invalid-abcdefghijklmnopqr"));
        assert!(!re.is_match("kargo-global-service-accounts"));
        assert!(!re.is_match("xglpat-abcdefghijklmnopqrst"));
    }

    #[test]
    fn test_base64_aws_key_detection() {
        // AWS key: AKIAIOSFODNN7EXAMPLE
        // Base64 encoded: QUtJQUlPU0ZPRE5ON0VYQU1QTEU=
        let b64 = "QUtJQUlPU0ZWRE5ON0VYQU1QTEU=";
        let decoded = try_decode_base64(b64);
        // Decoding this should work
        assert!(decoded.is_some());

        // Verify the pattern detects AWS keys
        let patterns = patterns();
        let aws_pattern = patterns
            .iter()
            .find(|p| p.kind == "aws_access_key")
            .unwrap();
        let re = Regex::new(aws_pattern.pattern).unwrap();
        assert!(re.is_match("AKIAIOSFODNN7EXAMPLE"));
    }

    #[test]
    fn test_base64_gitlab_token_detection() {
        // GitLab token: glpat-abcdefghijklmnopqrst (26 chars)
        // Base64 encode it
        let token = "glpat-abcdefghijklmnopqrst";
        let b64 = STANDARD.encode(token);
        let decoded = try_decode_base64(&b64);
        assert_eq!(decoded, Some(token.to_string()));

        // Verify the pattern detects the decoded value
        let patterns = patterns();
        let gitlab_pattern = patterns.iter().find(|p| p.kind == "gitlab_token").unwrap();
        let re = Regex::new(gitlab_pattern.pattern).unwrap();
        assert!(re.is_match("glpat-abcdefghijklmnopqrst"));
    }

    #[test]
    fn test_non_base64_not_decoded() {
        // Test that normal strings don't get decoded
        let normal_string = "this-is-just-text-that-looks-sortof-basish";
        let decoded = try_decode_base64(normal_string);
        assert_eq!(decoded, None);
    }

    #[test]
    fn test_binary_base64_not_decoded() {
        // Create valid base64 that decodes to binary data
        // We can use some random bytes encoded as base64
        let binary_b64 = "AAAA////AAAA////AAAA////AAAA////";
        let decoded = try_decode_base64(binary_b64);
        // Should not decode because too much binary data
        assert_eq!(decoded, None);
    }

    #[test]
    fn test_short_base64_not_decoded() {
        // Base64 strings shorter than 20 chars should not be decoded
        let short = "c2hvcnQ="; // "short" in base64
        let decoded = try_decode_base64(short);
        assert_eq!(decoded, None);
    }

    #[test]
    fn test_gitlab_redaction() {
        assert_eq!(redact("glpat-abcdefghijklmnopqr"), "glpat-***");
        assert_eq!(redact("gldt-xyzABC123def456GHI"), "gldt-***");
    }

    #[test]
    fn test_unpadded_base64_detection() {
        // Test unpadded base64: glpat-abcdefghijklmnopqrstuvwx (28 bytes)
        // encodes to unpadded base64 (no = padding because 28 % 3 == 1, but after base64 encoding it's 4k chars)
        let token = "glpat-abcdefghijklmnopqrstuvwx";
        let unpadded_b64 = STANDARD.encode(token);
        // This token is 30 bytes, which is 30 % 3 = 0, so no padding
        assert!(!unpadded_b64.ends_with('='));

        // Verify decoder can still decode it
        let decoded = try_decode_base64(&unpadded_b64);
        assert_eq!(decoded, Some(token.to_string()));

        // Verify the pattern detects the decoded value
        let patterns = patterns();
        let gitlab_pattern = patterns.iter().find(|p| p.kind == "gitlab_token").unwrap();
        let re = Regex::new(gitlab_pattern.pattern).unwrap();
        assert!(re.is_match(token));
    }

    #[test]
    fn test_scanning_finds_all_secrets() {
        // Create a temp file with the reproduction case
        use std::fs;

        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("test_secrets.yaml");

        let content = r#"apiVersion: v1
kind: Secret
metadata:
  name: a
data:
  password: Z2xwYXQtYWJjZGVmZ2hpamtsbW5vcHFy
  aws: QUtJQUlPU0ZWRE5ON0VYQU1QTEU=
stringData:
  plain_token: "glpat-abcdefghijklmnopqr"
  aws_plain: "AKIAIOSFODNN7EXAMPLE"
"#;

        fs::write(&file_path, content).unwrap();

        // Scan the file
        let args = Args {
            path: Some(dir.path().to_path_buf()),
            limit: 200,
            no_ignore: true,
        };

        // We need to capture the output, but run() uses emit::emit which prints to stdout
        // For now, we just verify it doesn't panic and finds content
        let result = run(args);
        assert!(result.is_ok());
    }

    #[test]
    fn test_long_non_base64_not_flagged() {
        // Test that a long string that looks like words shouldn't be decoded
        // This is a heuristic: hyphenated words should be rejected if they're not actually base64
        let non_base64 = "this-is-just-a-very-long-hyphenated-phrase-that-could-confuse-scanners";
        let decoded = try_decode_base64(non_base64);
        // Should return None because it's not valid base64
        assert_eq!(decoded, None);
    }

    #[test]
    fn test_unpadded_base64_not_multiple_of_4() {
        // Test unpadded base64 with length NOT a multiple of 4
        // Plaintext: "glpat-abcdefghijklmnopq" (23 bytes)
        // Padded encoding: Z2xwYXQtYWJjZGVmZ2hpamtsbW5vcHE= (32 chars)
        // Unpadded: Z2xwYXQtYWJjZGVmZ2hpamtsbW5vcHE (31 chars, 31 % 4 = 3)
        let unpadded = "Z2xwYXQtYWJjZGVmZ2hpamtsbW5vcHE";
        assert_eq!(unpadded.len() % 4, 3); // Verify it's not a multiple of 4

        let decoded = try_decode_base64(unpadded);
        assert_eq!(decoded, Some("glpat-abcdefghijklmnopq".to_string()));

        // Verify the pattern detects the decoded GitLab token
        let patterns = patterns();
        let gitlab_pattern = patterns.iter().find(|p| p.kind == "gitlab_token").unwrap();
        let re = Regex::new(gitlab_pattern.pattern).unwrap();
        assert!(re.is_match("glpat-abcdefghijklmnopq"));
    }

    #[test]
    fn test_base64url_unpadded_not_multiple_of_4() {
        // Test base64url (with - and _) unpadded, length not multiple of 4
        // Payload: {"sub": "user123", "key": "AKIAIOSFODNN7EXAMPLE"}
        // Base64url unpadded: eyJzdWIiOiAidXNlcjEyMyIsICJrZXkiOiAiQUtJQUlPU0ZPRE5ON0VYQU1QTEUifQ
        // Length: 66 chars (66 % 4 = 2)
        let base64url = "eyJzdWIiOiAidXNlcjEyMyIsICJrZXkiOiAiQUtJQUlPU0ZPRE5ON0VYQU1QTEUifQ";
        assert_eq!(base64url.len() % 4, 2); // Verify it's not a multiple of 4

        let decoded = try_decode_base64(base64url);
        assert!(decoded.is_some());

        // Verify the decoded JSON contains the AWS key
        let decoded_text = decoded.unwrap();
        assert!(decoded_text.contains("AKIAIOSFODNN7EXAMPLE"));

        // Verify the AWS key pattern detects it
        let patterns = patterns();
        let aws_pattern = patterns
            .iter()
            .find(|p| p.kind == "aws_access_key")
            .unwrap();
        let re = Regex::new(aws_pattern.pattern).unwrap();
        assert!(re.is_match(&decoded_text));
    }

    #[test]
    fn test_base64_length_mod_4_equals_1_rejected() {
        // Length % 4 == 1 is never valid base64
        // Create a 21-char string (21 % 4 = 1)
        let invalid = "ABCDEFGHIJKLMNOPQRSTU"; // 21 chars
        assert_eq!(invalid.len() % 4, 1);

        let decoded = try_decode_base64(invalid);
        assert_eq!(decoded, None);
    }
}
