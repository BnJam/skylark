# skylark

[![CI](https://github.com/BnJam/skylark/actions/workflows/ci.yml/badge.svg)](https://github.com/BnJam/skylark/actions/workflows/ci.yml)

Codebase intelligence CLI for agents. Turns raw source and git history into structured NDJSON
signals spanning navigation, structural analysis, and architectural investigation — without
requiring any index or persistence beyond `rg` and `git`.

Every command is a query. The tool has no opinions about quality.

## Why this exists

Skylark is a codebase intelligence toolkit designed for AI agents. It turns raw source code and git history into structured NDJSON signals. Every command is stateless — no index or persistence required. With 30 subcommands spanning navigation, structural analysis, behavioural analysis, and security/quality, Skylark provides comprehensive codebase insights. Tree-sitter accurate symbol extraction for 7 languages with regex fallbacks ensures broad compatibility. All output is NDJSON with a consistent envelope — trivially parseable by agents.

## Install

Download a release archive for your platform from [GitHub Releases](https://github.com/BnJam/skylark/releases), extract it, and place the `skylark` binary anywhere on your `PATH`.

To build from a checkout, use a user-local prefix by default:

```bash
bash install.sh
```

Choose another installation directory with `--prefix DIR` or `SKYLARK_INSTALL_DIR=DIR`.
The installer does not require root access. Source builds also work with:

```bash
cargo install --locked --path crates/skylark
```

On Windows, download the release ZIP and run the PowerShell installer from this repository:

```powershell
Invoke-WebRequest https://raw.githubusercontent.com/BnJam/skylark/main/install.ps1 -OutFile install.ps1
Set-ExecutionPolicy -Scope Process Bypass
.\install.ps1
```

The Windows installer uses `%LOCALAPPDATA%\Programs\Skylark` by default, verifies release checksums, and updates the user PATH without requiring administrator access. Use `-InstallDir` to choose another location or `-NoPathUpdate` to manage PATH yourself.

The binary is self-contained. Tree-sitter grammars for 7 languages are embedded at compile
time — no external tree-sitter installation required.

### Dependencies

| Dep | Required | Used by |
|---|---|---|
| `rg` (ripgrep) | yes | search, grep, all content scanning |
| `git` | yes | history, changed, cochange, hotspots |

Install ripgrep via Homebrew (`brew install ripgrep`), apt (`apt install ripgrep`), or the Windows ripgrep release/package. Git for Windows is required on Windows.
Skylark resolves both tools through `PATH`; set `SKYLARK_GIT` or `SKYLARK_RG` when a tool is installed at a non-standard path. Run `skylark doctor` to verify the runtime environment.

Supported release targets are Linux x86_64/aarch64, macOS x86_64/Apple Silicon, and Windows x86_64 MSVC. Containers should provide `git` and `rg` in the image; the repository includes a non-root `Dockerfile` smoke path.

### Container

Build the local image from this repository:

```bash
docker build -t skylark:local .
```

Run `skylark` over a codebase by mounting that repository at `/workspace` and setting it as
the working directory:

```bash
docker run --rm \
  --volume "$PWD:/workspace:ro" \
  --workdir /workspace \
  skylark:local search README --limit 5
```

For iterative use, start a shell in the mounted repository and run `skylark` commands from
inside the container:

```bash
docker run --rm -it \
  --entrypoint /bin/bash \
  --volume "$PWD:/workspace:ro" \
  --workdir /workspace \
  skylark:local

skylark doctor
skylark outline src --limit 20
```

Use `:rw` instead of `:ro` only when a workflow needs to write into the mounted codebase.
The image runs as the non-root `skylark` user and includes `git` and `rg`.

## Quick start

```bash
skylark --version               # Show version info
skylark doctor                  # Check system dependencies and environment
skylark search <query>          # find files by name (no file reads)
skylark outline <path>          # map symbols — tree-sitter accurate for 7 languages
skylark hotspots                # Tornhill churn × complexity ranked
skylark lint                    # static checks: 10 rules across sh/py/ts/js/go/rust
```

## Commands

### Navigation

| Command | Description |
|---|---|
| `skylark search <query>` | Find files by name (fast — reads no files) |
| `skylark search <query> --content` | Find files by content |
| `skylark search <query> --content --fuzzy-lines` | Fuzzy-match and rank content lines |
| `skylark outline <path>` | Map symbols — tree-sitter first, rg fallback |
| `skylark show <path[:start-end]>` | Read a file or line range |
| `skylark context <path:line> [-C N]` | Read N lines of context around a location |
| `skylark grep <pattern> [path]` | Regex search with structured match output |
| `skylark changed [--diff] [--staged]` | Files modified in the working tree |
| `skylark history [path]` | Git log, optionally scoped to a path |
| `skylark blast-radius <symbol>` | Definitions (tree-sitter) + references (rg) for a symbol |
| `skylark changed-symbols [--staged]` | Symbols touched by the current diff |

### Structural analysis

| Command | Description |
|---|---|
| `skylark complexity [path] [--exclude GLOB] [--skip-generated] [--sort] [--min N]` | Cyclomatic + cognitive complexity per function |
| `skylark entropy [path] [--sort]` | Shannon entropy + gzip compression ratio per file |
| `skylark imports [path] [--type EXT]` | Import/require graph (Go package-level semantics; 8 languages) |
| `skylark coupling [path]` | Uncle Bob package coupling — Ca, Ce, I, A, D' |
| `skylark hotspots [path] [--since DATE] [--skip-generated]` | Tornhill hotspots — churn × complexity ranked |
| `skylark callgraph [path] [--god-threshold N]` | Function call graph — fan-in, fan-out, god-function detection |
| `skylark clones [path] [--min-lines N] [--threshold F]` | Clone detection — type-2 (renamed-identifier) + partial block clones |
| `skylark pkg-graph [path] [--type cargo\|go\|node\|python]` | Package/crate dependency graph from manifests |
| `skylark rank [path] [--pkg-graph]` | PageRank over import graph (architecturally load-bearing files) |
| `skylark trophic [path] [--pkg-graph]` | Trophic height + incoherence (layering conformance) |

### Behavioural & historical analysis

| Command | Description |
|---|---|
| `skylark resonance [path] [--since DATE]` | File co-change resonance (Jaccard coupling across git history) |
| `skylark half-life [path] [--since DATE]` | Code half-life per file (exponential decay fit on blame ages) |
| `skylark ownership [path] [--since DATE]` | Gini ownership concentration per file (bus-factor risk) |
| `skylark churn [path] [--sort] [--since DATE]` | Per-function churn: commit count, authors, half-life via blame |
| `skylark diff [base_ref] [--min-complexity-delta N]` | Semantic diff at symbol level (added/removed/modified) |

### Security & quality

| Command | Description |
|---|---|
| `skylark secrets [path]` | Scan for hardcoded credentials and API keys |
| `skylark lint [path...] [--severity LEVEL] [--rule ID]` | Static rule checks — emits `lint.finding` + `lint.summary` |
| `skylark shadow [path] [--locals] [--allow NAME]` | Go closure parameters shadowing outer bindings (testing `t`/`b`/`f` exempt) |
| `skylark deadcode [path] [--include-exported]` | Dead code: functions with no internal callers (candidates only) |
| `skylark coverage [path] [--report FILE]` | Coverage from instrumented reports (lcov, Go cover profile); never estimated |
| `skylark doctor` | Check system dependencies and environment |

## Benchmarks

Skylark provides deep analytical capabilities across multiple dimensions:

- **7 languages with tree-sitter**: Rust, Python, JS, TS/TSX, Go, Bash
- **8 languages for import extraction**: Rust, Python, JS/TS, Go, Java, Ruby, Bash (CommonJS)
- **Shannon entropy + gzip compression ratio** per file
- **Cyclomatic + cognitive complexity** per function
- **Uncle Bob package coupling metrics** (Ca, Ce, I, A, D')
- **Tornhill-style hotspots** (churn × complexity)
- **PageRank + trophic incoherence analysis** over import or manifest graphs
- **Type-2 clone detection** via k-gram winnowing, plus partial block clones (shared contiguous run ≥ ~15 lines reported even when whole-function similarity is low)
- **Per-function churn** via blame + half-life decay fit
- **Semantic diff between git refs** at the symbol level
- **Dead-code detection** via call-graph fan-in (with framework entry-point awareness)
- **9 secrets pattern types** (API keys, PEM keys, tokens, etc.)
- **30 stateless subcommands**, covering navigation → analysis → security/quality

## Output

All output is NDJSON — one JSON object per line. Every command ends with a `meta` line:

```json
{"schema":"skylark","schema_version":"1","type":"meta","data":{"count":N,"truncated":false,"duration_ms":N}}
```

Always check `meta.truncated`. If `true`, narrow the query or raise `--limit` before proceeding.

## Architecture

```
skylark binary             # portable compiled binary; no repository files required at runtime
install.sh              # source build and user-local install; supports --prefix
install.ps1             # Windows release installer; verifies checksums and updates user PATH
Dockerfile              # non-root container image with git and rg
crates/core/            # shared: emit, rg, git, ts (tree-sitter in-process)
crates/<skill>/         # one crate per subcommand
lib/queries/<lang>.scm  # tree-sitter queries (embedded at compile time, kept for reference)
skills/skylark/SKILL.md    # canonical agent skill definition
tests/                  # cargo unit tests in crates; bats integration suite via tests/run.sh
```

## Contributing

Skylark welcomes contributions. Whether you're adding a new subcommand, fixing a bug, or improving documentation, here's how to get started:

Edit source in `crates/`. Run `bash install.sh` on Unix or `cargo build --locked -p skylark` on Windows.
Integration tests: `bash tests/run.sh` (needs `bats` and `jq`).

For detailed instructions on adding new subcommands, code style guidelines, testing, and CI processes, see [CONTRIBUTING.md](CONTRIBUTING.md).

## Agent integration

The binary embeds its agent skill. Install it for Claude Code (or any agent's skills dir):

```bash
mkdir -p ~/.claude/skills/skylark
skylark skill > ~/.claude/skills/skylark/SKILL.md
```

From a checkout, `./scripts/install-skill.sh` symlinks `skills/skylark/SKILL.md` into Claude Code, Codex, pi and opencode skill dirs (`--status` shows where).
