mod cli;

fn main() -> anyhow::Result<()> {
    use clap::Parser;
    cli::Cli::parse().run()
}
