use std::ffi::{OsStr, OsString};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Git,
    Ripgrep,
}

impl Tool {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Ripgrep => "rg",
        }
    }

    pub const fn env_var(self) -> &'static str {
        match self {
            Self::Git => "SKYLARK_GIT",
            Self::Ripgrep => "SKYLARK_RG",
        }
    }
}

pub fn command(tool: Tool) -> Command {
    Command::new(executable(tool))
}

pub fn executable(tool: Tool) -> OsString {
    std::env::var_os(tool.env_var())
        .filter(|value| value.as_os_str() != OsStr::new(""))
        .unwrap_or_else(|| OsString::from(tool.name()))
}

/// Resolve the actual binary path for `tool`, honouring the `SKYLARK_*` override
/// and searching `PATH`. Returns `None` when the binary cannot be found so
/// callers can fall back to a built-in implementation or emit a clear
/// diagnostic instead of a cryptic "No such file or directory" OS error.
pub fn available(tool: Tool) -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os(tool.env_var()) {
        let p = std::path::PathBuf::from(p);
        return if p.is_file() { Some(p) } else { None };
    }
    find_in_path(tool.name())
}

fn find_in_path(name: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for cand in candidate_binaries(&dir, name) {
            if is_executable(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

#[cfg(windows)]
fn candidate_binaries(dir: &std::path::Path, name: &str) -> Vec<std::path::PathBuf> {
    vec![dir.join(format!("{name}.exe")), dir.join(name)]
}

#[cfg(not(windows))]
fn candidate_binaries(dir: &std::path::Path, name: &str) -> Vec<std::path::PathBuf> {
    vec![dir.join(name)]
}

#[cfg(unix)]
fn is_executable(p: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(p: &std::path::Path) -> bool {
    p.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_executable_names_are_platform_neutral() {
        assert_eq!(Tool::Git.name(), "git");
        assert_eq!(Tool::Ripgrep.name(), "rg");
    }

    #[test]
    fn tool_environment_names_are_stable() {
        assert_eq!(Tool::Git.env_var(), "SKYLARK_GIT");
        assert_eq!(Tool::Ripgrep.env_var(), "SKYLARK_RG");
    }
}
