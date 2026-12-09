use skylark_core::tools::{self, Tool};
use std::fs;

#[derive(Debug, clap::Args)]
pub struct Args {}

pub fn run(_args: Args) -> anyhow::Result<()> {
    let start = std::time::Instant::now();
    let mut ok = 0;
    let mut warn = 0;
    let mut fail = 0;

    // Check 1: git available
    let git_check = check_git_available();
    emit_check(&git_check);
    match git_check.status.as_str() {
        "ok" => ok += 1,
        "warn" => warn += 1,
        "fail" => fail += 1,
        _ => {}
    }

    // Check 2: rg available
    let rg_check = check_rg_available();
    emit_check(&rg_check);
    match rg_check.status.as_str() {
        "ok" => ok += 1,
        "warn" => warn += 1,
        "fail" => fail += 1,
        _ => {}
    }

    // Check 3: git repo
    let git_repo_check = check_git_repo();
    emit_check(&git_repo_check);
    match git_repo_check.status.as_str() {
        "ok" => ok += 1,
        "warn" => warn += 1,
        "fail" => fail += 1,
        _ => {}
    }

    // Check 4: write permissions
    let write_check = check_write_permissions();
    emit_check(&write_check);
    match write_check.status.as_str() {
        "ok" => ok += 1,
        "warn" => warn += 1,
        "fail" => fail += 1,
        _ => {}
    }

    // Check 5: tree-sitter grammars
    let ts_check = check_tree_sitter();
    emit_check(&ts_check);
    match ts_check.status.as_str() {
        "ok" => ok += 1,
        "warn" => warn += 1,
        "fail" => fail += 1,
        _ => {}
    }

    // Summary
    let overall = if fail > 0 {
        "fail"
    } else if warn > 0 {
        "warn"
    } else {
        "ok"
    };

    skylark_core::emit::emit(
        "doctor.summary",
        serde_json::json!({
            "ok": ok,
            "warn": warn,
            "fail": fail,
            "overall": overall
        }),
    );
    skylark_core::emit::meta(ok + warn + fail, false, start);

    // Exit code
    let exit_code = match overall {
        "ok" => 0,
        "warn" => 1,
        "fail" => 2,
        _ => 0,
    };

    std::process::exit(exit_code);
}

fn emit_check(check: &DoctorCheck) {
    let json = serde_json::json!({
        "schema": "skylark",
        "schema_version": "1",
        "type": "doctor.check",
        "data": {
            "name": check.name,
            "status": check.status,
            "message": check.message
        }
    });
    println!("{}", json);
}

struct DoctorCheck {
    name: String,
    status: String,
    message: String,
}

fn check_tool_available(
    tool: Tool,
    check_name: &str,
    extract_version: impl Fn(&str) -> &str,
) -> DoctorCheck {
    match tools::command(tool).arg("--version").output() {
        Ok(output) => {
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let version = extract_version(&stdout).to_string();
                DoctorCheck {
                    name: check_name.to_string(),
                    status: "ok".to_string(),
                    message: version,
                }
            } else {
                DoctorCheck {
                    name: check_name.to_string(),
                    status: "fail".to_string(),
                    message: format!("{} command failed", tool.name()),
                }
            }
        }
        Err(_) => {
            let hint = match tool {
                Tool::Ripgrep => "ripgrep not found — install it (`brew install ripgrep`, `cargo install ripgrep`, or from https://github.com/BurntSushi/ripgrep) or set SKYLARK_RG to the rg binary; without it most commands fall back to a slower built-in directory walk",
                _ => "",
            };
            DoctorCheck {
                name: check_name.to_string(),
                status: "fail".to_string(),
                message: if hint.is_empty() {
                    format!(
                        "{} not found in PATH or {} is invalid",
                        tool.name(),
                        tool.env_var()
                    )
                } else {
                    hint.to_string()
                },
            }
        }
    }
}

fn check_git_available() -> DoctorCheck {
    check_tool_available(Tool::Git, "git_available", |s| s.trim())
}

fn check_rg_available() -> DoctorCheck {
    check_tool_available(Tool::Ripgrep, "rg_available", |s| {
        s.lines().next().unwrap_or("")
    })
}

fn check_git_repo() -> DoctorCheck {
    match tools::command(Tool::Git)
        .args(["rev-parse", "--git-dir"])
        .output()
    {
        Ok(output) => {
            if output.status.success() {
                DoctorCheck {
                    name: "git_repo".to_string(),
                    status: "ok".to_string(),
                    message: "Current directory is a git repository".to_string(),
                }
            } else {
                DoctorCheck {
                    name: "git_repo".to_string(),
                    status: "fail".to_string(),
                    message: "Not a git repository".to_string(),
                }
            }
        }
        Err(_) => DoctorCheck {
            name: "git_repo".to_string(),
            status: "fail".to_string(),
            message: "git command not available".to_string(),
        },
    }
}

fn check_write_permissions() -> DoctorCheck {
    let test_file = std::env::current_dir()
        .map(|p| p.join(".skylark_write_test"))
        .unwrap_or_else(|_| std::path::PathBuf::from(".skylark_write_test"));

    match fs::write(&test_file, "test") {
        Ok(_) => {
            let _ = fs::remove_file(&test_file);
            DoctorCheck {
                name: "write_permissions".to_string(),
                status: "ok".to_string(),
                message: "Write permissions confirmed".to_string(),
            }
        }
        Err(e) => DoctorCheck {
            name: "write_permissions".to_string(),
            status: "fail".to_string(),
            message: format!("Cannot write to current directory: {}", e),
        },
    }
}

fn check_tree_sitter() -> DoctorCheck {
    // Try to parse a simple Rust snippet using tree-sitter
    let code = r#"
fn main() {
    println!("Hello, world!");
}
"#;

    let mut parser = tree_sitter::Parser::new();
    match parser.set_language(&tree_sitter_rust::language()) {
        Ok(_) => match parser.parse(code, None) {
            Some(tree) => {
                if tree.root_node().has_error() {
                    DoctorCheck {
                        name: "tree_sitter_grammars".to_string(),
                        status: "warn".to_string(),
                        message: "Tree-sitter parsed with errors".to_string(),
                    }
                } else {
                    DoctorCheck {
                        name: "tree_sitter_grammars".to_string(),
                        status: "ok".to_string(),
                        message: "Tree-sitter Rust grammar working".to_string(),
                    }
                }
            }
            None => DoctorCheck {
                name: "tree_sitter_grammars".to_string(),
                status: "fail".to_string(),
                message: "Tree-sitter failed to parse".to_string(),
            },
        },
        Err(e) => DoctorCheck {
            name: "tree_sitter_grammars".to_string(),
            status: "fail".to_string(),
            message: format!("Failed to load Rust grammar: {}", e),
        },
    }
}
