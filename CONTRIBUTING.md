# Contributing to Skylark

## How to add a new subcommand

1. Create a new crate under `crates/<name>/`
2. Add `Cargo.toml`:
   ```toml
   [package]
   name    = "<name>"
   version.workspace = true
   edition.workspace = true
   
   [dependencies]
   skylark-core.workspace = true
   anyhow.workspace     = true
   clap.workspace       = true
   serde_json.workspace = true
   ```
3. Add `src/lib.rs` with:
   - A `#[derive(Debug, clap::Args)] pub struct Args { ... }`
   - A `pub fn run(args: Args) -> anyhow::Result<()>` function
   - Use `skylark_core::emit::emit()` to output NDJSON
   - End with `skylark_core::emit::meta(count, truncated, start)`
4. Register in `crates/skylark/src/cli.rs`:
   - Add `<Name>(<name>::Args)` to the `Cmd` enum
   - Add `Cmd::<Name>(a) => <name>::run(a)` to the match
5. Add `<name> = { path = "../<name>" }` to `crates/skylark/Cargo.toml`
6. Add `"<name>"` to workspace `members` in root `Cargo.toml`

## Code style

- Use `anyhow::Result` at crate boundaries
- Use `thiserror` for typed errors in core
- All subcommands emit NDJSON via `skylark_core::emit`
- Every command ends with a `meta` line
- Use `std::sync::OnceLock` for compiled regex patterns
- Prefer `&'static str` for rule patterns and string literals

## Running tests

```bash
cargo test --workspace      # unit tests
bash tests/run.sh           # bats integration suite (needs bats, jq)
```

## Code quality

```bash
cargo fmt --check           # Format check
cargo clippy -- -D warnings # Lint check
```

## Adding tests to a crate

Add a `#[cfg(test)] mod tests { ... }` block to the source file.
Use `insta` for snapshot tests if needed, or standard `assert_eq!` assertions.

## Building and installing

```bash
bash install.sh                         # install to $HOME/.local/bin
bash install.sh --prefix /tmp/skylark-bin  # install to a custom prefix
cargo install --locked --path crates/skylark
```

Skylark invokes `git` and `rg` directly, without a shell. Set `SKYLARK_GIT` or `SKYLARK_RG` when testing non-standard tool locations.
On Windows, build with `cargo build --locked -p skylark`, run `tests/windows-smoke.ps1`, and use `install.ps1` to test release-style installation.

## CI

GitHub Actions runs on every push to main and every PR:
- `cargo fmt --check`
- `cargo clippy -- -D warnings`
- `cargo test --workspace`
- `cargo build --release`
- `cargo test --doc --workspace`
- bats integration suite (`integration.yml`)
