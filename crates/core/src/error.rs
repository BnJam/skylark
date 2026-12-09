use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("ripgrep (rg) not found — {hint}")]
    RipgrepMissing { hint: String },
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Other(String),
}

pub const RG_FIX_HINT: &str =
    "install ripgrep (`brew install ripgrep`, `cargo install ripgrep`, or from \
     https://github.com/BurntSushi/ripgrep) or set SKYLARK_RG to the rg binary path; \
     run `skylark doctor` to verify";

impl Error {
    /// Map a spawn failure onto a clear "ripgrep missing" diagnostic when the
    /// executable simply was not found, instead of the raw
    /// "I/O error: No such file or directory (os error 2)".
    pub fn io_spawn_context(rt: &std::io::Error, tool: &str) -> Error {
        if rt.kind() == std::io::ErrorKind::NotFound && tool == "rg" {
            Error::RipgrepMissing {
                hint: RG_FIX_HINT.to_owned(),
            }
        } else {
            Error::Io(std::io::Error::from(rt.kind()))
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn test_error_io_conversion() {
        let io_error = io::Error::new(io::ErrorKind::NotFound, "file not found");
        let error: Error = io_error.into();

        match error {
            Error::Io(_) => (), // Expected
            _ => panic!("Expected Io error variant"),
        }

        // Check the error message contains our text
        let error_string = error.to_string();
        assert!(error_string.contains("file not found") || error_string.contains("I/O error"));
    }

    #[test]
    fn test_error_io_conversion_from_std_io_error() {
        let io_error = io::Error::new(io::ErrorKind::PermissionDenied, "permission denied");
        let error: Error = Error::from(io_error);

        assert!(matches!(error, Error::Io(_)));
    }

    #[test]
    fn test_error_other_message() {
        let message = "something went wrong".to_string();
        let error = Error::Other(message.clone());

        let error_string = error.to_string();
        assert!(error_string.contains(&message));
    }

    #[test]
    fn test_error_other_with_empty_string() {
        let error = Error::Other("".to_string());
        assert_eq!(error.to_string(), "");
    }

    #[test]
    fn test_error_other_with_special_characters() {
        let message = "Error: \"quoted\" & ampersand".to_string();
        let error = Error::Other(message.clone());
        assert!(error.to_string().contains("quoted"));
    }

    #[test]
    fn test_error_json_conversion() {
        // Create a serde_json error by trying to parse invalid JSON
        let json_error = serde_json::from_str::<serde_json::Value>("invalid json").unwrap_err();
        let error: Error = json_error.into();

        match error {
            Error::Json(_) => (), // Expected
            _ => panic!("Expected Json error variant"),
        }
    }

    #[test]
    fn test_result_type_alias() {
        // Test that the Result type alias works correctly
        let ok_result: Result<i32> = Ok(42);
        assert!(ok_result.is_ok());
        assert_eq!(ok_result.unwrap(), 42);

        let err_result: Result<i32> = Err(Error::Other("test error".to_string()));
        assert!(err_result.is_err());
    }

    #[test]
    fn test_error_debug_format() {
        let error = Error::Other("test".to_string());
        let debug_string = format!("{:?}", error);
        assert!(debug_string.contains("Other") || debug_string.contains("test"));
    }

    #[test]
    fn test_multiple_io_errors() {
        // Test that different IO errors all convert correctly
        let errors = vec![
            io::Error::new(io::ErrorKind::NotFound, "not found"),
            io::Error::new(io::ErrorKind::Interrupted, "interrupted"),
            io::Error::new(io::ErrorKind::InvalidData, "invalid data"),
        ];

        for io_err in errors {
            let error: Error = io_err.into();
            assert!(matches!(error, Error::Io(_)));
        }
    }
}
