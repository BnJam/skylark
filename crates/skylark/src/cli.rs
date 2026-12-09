use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "skylark",
    about = "Codebase intelligence toolkit for agents",
    version
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Cmd,
}

#[derive(Subcommand)]
pub enum Cmd {
    // Navigation
    Search(search::Args),
    Grep(grep::Args),
    Show(show::Args),
    Context(context::Args),
    Outline(outline::Args),
    Changed(changed::Args),
    History(history::Args),
    ChangedSymbols(changed_symbols::Args),
    BlastRadius(blast_radius::Args),
    // Structural analysis
    Complexity(complexity::Args),
    Entropy(entropy::Args),
    Coupling(coupling::Args),
    Hotspots(hotspots::Args),
    Callgraph(callgraph::Args),
    Clones(clones::Args),
    Imports(imports::Args),
    // Behavioural & historical
    Resonance(resonance::Args),
    HalfLife(half_life::Args),
    Ownership(ownership::Args),
    // Graph-theoretic
    Rank(rank::Args),
    Trophic(trophic::Args),
    PkgGraph(pkg_graph::Args),
    Churn(churn::Args),
    Diff(diff::Args),
    Deadcode(deadcode::Args),
    Coverage(coverage::Args),
    // Security & quality
    Lint(lint::Args),
    Secrets(secrets::Args),
    // Misc
    Doctor(doctor::Args),
}

impl Cli {
    pub fn run(self) -> anyhow::Result<()> {
        match self.command {
            Cmd::Search(a) => search::run(a),
            Cmd::Grep(a) => grep::run(a),
            Cmd::Show(a) => show::run(a),
            Cmd::Context(a) => context::run(a),
            Cmd::Outline(a) => outline::run(a),
            Cmd::Changed(a) => changed::run(a),
            Cmd::History(a) => history::run(a),
            Cmd::ChangedSymbols(a) => changed_symbols::run(a),
            Cmd::BlastRadius(a) => blast_radius::run(a),
            Cmd::Complexity(a) => complexity::run(a),
            Cmd::Entropy(a) => entropy::run(a),
            Cmd::Coupling(a) => coupling::run(a),
            Cmd::Hotspots(a) => hotspots::run(a),
            Cmd::Callgraph(a) => callgraph::run(a),
            Cmd::Clones(a) => clones::run(a),
            Cmd::Imports(a) => imports::run(a),
            Cmd::Resonance(a) => resonance::run(a),
            Cmd::HalfLife(a) => half_life::run(a),
            Cmd::Ownership(a) => ownership::run(a),
            Cmd::Rank(a) => rank::run(a),
            Cmd::Trophic(a) => trophic::run(a),
            Cmd::PkgGraph(a) => pkg_graph::run(a),
            Cmd::Churn(a) => churn::run(a),
            Cmd::Diff(a) => diff::run(a),
            Cmd::Deadcode(a) => deadcode::run(a),
            Cmd::Coverage(a) => coverage::run(a),
            Cmd::Lint(a) => lint::run(a),
            Cmd::Secrets(a) => secrets::run(a),
            Cmd::Doctor(a) => doctor::run(a),
        }
    }
}
