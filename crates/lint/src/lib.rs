mod check;
mod output;
mod rule;

use skylark_core::emit;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    pub paths: Vec<PathBuf>,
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
    let targets = if args.paths.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        args.paths.clone()
    };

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

        for target in &targets {
            let findings = match r.mode {
                rule::Mode::Presence => check::check_presence(&r, target, effective_type)?,
                rule::Mode::Absence => check::check_absence(&r, target, effective_type)?,
            };
            all_findings.extend(findings);
        }
    }

    let mut seen = HashSet::new();
    all_findings.retain(|f| seen.insert((f.path.clone(), f.line, f.rule.clone())));

    output::sort_and_emit(&all_findings, args.limit);

    emit::meta(
        all_findings.len().min(args.limit),
        all_findings.len() > args.limit,
        start,
    );
    Ok(())
}
