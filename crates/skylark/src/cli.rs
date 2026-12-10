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
    /// Find files by name, or by content with --content
    Search(search::Args),
    /// Regex search with line context
    Grep(grep::Args),
    /// Read a file or line range
    Show(show::Args),
    /// Read lines around a location
    Context(context::Args),
    /// Map symbols in a file or directory (tree-sitter)
    Outline(outline::Args),
    /// Files modified in the working tree
    Changed(changed::Args),
    /// Git log for a path
    History(history::Args),
    /// Symbols touched by the current diff
    ChangedSymbols(changed_symbols::Args),
    /// Definitions and references of a symbol
    BlastRadius(blast_radius::Args),
    // Structural analysis
    /// Cyclomatic and cognitive complexity per function
    Complexity(complexity::Args),
    /// Shannon entropy and compression ratio per file
    Entropy(entropy::Args),
    /// Package coupling metrics (Ca, Ce, I, A, D')
    Coupling(coupling::Args),
    /// Files ranked by churn × complexity
    Hotspots(hotspots::Args),
    /// Function call graph with fan-in and fan-out
    Callgraph(callgraph::Args),
    /// Type-2 and partial block clone pairs
    Clones(clones::Args),
    /// Import statements (Go at package level)
    Imports(imports::Args),
    // Behavioural & historical
    /// Files that co-change across git history
    Resonance(resonance::Args),
    /// Code half-life per file from blame ages
    HalfLife(half_life::Args),
    /// Ownership concentration (Gini) per file
    Ownership(ownership::Args),
    // Graph-theoretic
    /// PageRank over the import or package graph
    Rank(rank::Args),
    /// Trophic levels and layering incoherence
    Trophic(trophic::Args),
    /// Package dependency graph from manifests
    PkgGraph(pkg_graph::Args),
    /// Per-function churn, authors and half-life
    Churn(churn::Args),
    /// Symbol-level diff against a base ref
    Diff(diff::Args),
    /// Functions with no internal callers (candidates)
    Deadcode(deadcode::Args),
    /// Coverage from instrumented reports (lcov, Go cover profile)
    Coverage(coverage::Args),
    /// Go closure parameters (and optionally locals) shadowing outer bindings
    Shadow(shadow::Args),
    // Security & quality
    /// Static rule checks
    Lint(lint::Args),
    /// Hardcoded credentials and API keys
    Secrets(secrets::Args),
    // Misc
    /// Check git, rg, and tree-sitter setup
    Doctor(doctor::Args),
    /// Print the agent skill (SKILL.md) matching this binary
    Skill,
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
            Cmd::Shadow(a) => shadow::run(a),
            Cmd::Lint(a) => lint::run(a),
            Cmd::Secrets(a) => secrets::run(a),
            Cmd::Doctor(a) => doctor::run(a),
            Cmd::Skill => {
                print!("{}", include_str!("../../../skills/skylark/SKILL.md"));
                Ok(())
            }
        }
    }
}
