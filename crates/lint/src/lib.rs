mod check;
mod output;
mod rule;

use skylark_core::emit;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    pub path: Option<PathBuf>,
    #[arg(long = "type")]
    pub file_type: Option<String>,
    #[arg(long)]
    pub severity: Option<String>,
    #[arg(long)]
    pub rule: Option<String>,
    #[arg(long, default_value = "200")]
    pub limit: usize,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));

    let mut all_findings = Vec::new();

    for r in rule::rules() {
        if let Some(s) = &args.severity {
            if s != r.severity {
                continue;
            }
        }
        if let Some(rid) = &args.rule {
            if rid != r.id {
                continue;
            }
        }

        let effective_type = args.file_type.as_deref().or(r.file_type);

        let findings = match r.mode {
            rule::Mode::Presence => check::check_presence(&r, &target, effective_type)?,
            rule::Mode::Absence => check::check_absence(&r, &target, effective_type)?,
        };

        all_findings.extend(findings);
    }

    output::sort_and_emit(&all_findings, args.limit);

    emit::meta(
        all_findings.len().min(args.limit),
        all_findings.len() > args.limit,
        start,
    );
    Ok(())
}
