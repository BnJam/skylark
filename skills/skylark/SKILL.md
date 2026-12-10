---
name: skylark
description: "Codebase intelligence CLI for agents — turns source and git history into structured NDJSON signals via composable subcommands."
allowed-tools: Bash
---

# Skylark — Codebase Intelligence CLI

`skylark` is a compiled Rust binary available as `skylark` on PATH. The Unix installer defaults to `$HOME/.local/bin/skylark`; the Windows installer defaults to `%LOCALAPPDATA%\Programs\Skylark\skylark.exe`. It turns raw source and
git history into structured NDJSON signals spanning navigation, structural analysis, and
architectural investigation — without any index or persistence beyond `rg` and `git`.
Every command is a query. The tool has no opinions about quality.

Tree-sitter grammars for 7 languages (Rust, Python, JS, TS/TSX, Go, Bash) are embedded in
the binary — no external tree-sitter installation required.

## Quick start

```text
skylark search <query>    # find files by name
skylark outline <path>    # map symbols (tree-sitter accurate)
skylark hotspots          # churn × complexity ranked
skylark lint              # static rule checks across all languages
```

> **Note:** Add the install directory to PATH before invoking `skylark`. Set `SKYLARK_BIN` to the full executable path when PATH changes are unavailable.

## Command reference

### Navigation

| Task | Command |
| :--- | :--- |
| Find files by name | `skylark search <query> [--type EXT] [--case-sensitive] [--exclude GLOB] [--limit N]` |
| Find files by content | `skylark search <query> --content [--type EXT] [--case-sensitive] [--exclude GLOB] [--limit N]` |
| Fuzzy-match content lines | `skylark search <query> --content --fuzzy-lines [--type EXT] [--exclude GLOB] [--limit N]` |
| Map symbols in a file or dir | `skylark outline <path> [--type EXT] [--exclude GLOB] [--limit N]` |
| Map symbols with parameter/return signatures | `skylark outline <path> --signatures [--type EXT] [--exclude GLOB] [--limit N]` |
| Read a file or line range | `skylark show <path[:start-end]> [--max-lines N]` |
| Read lines around a location | `skylark context <path:line> [-C N]` |
| Regex search with context | `skylark grep <pattern> [path] [--type EXT] [--case-sensitive] [--exclude GLOB] [--limit N]` |
| Files modified in the working tree | `skylark changed [--diff] [--staged] [--limit N]` |
| Git log | `skylark history [path] [--limit N] [--author A] [--since DATE]` |
| All definitions + references for a symbol | `skylark blast-radius <symbol> [--path P] [--limit N]` |
| Symbols touched by current diff | `skylark changed-symbols [--staged] [--base REF]` |

### Structural analysis

| Task | Command |
| :--- | :--- |
| Cyclomatic + cognitive complexity per function | `skylark complexity [path] [--type EXT] [--exclude GLOB] [--skip-generated] [--sort] [--min N] [--limit N]` |
| Shannon entropy + compression ratio per file | `skylark entropy [path] [--type EXT] [--sort] [--min-entropy N] [--limit N]` |
| Import graph with Go package-level semantics | `skylark imports [path] [--type EXT] [--no-ignore] [--limit N]` |
| Uncle Bob package coupling (Ca/Ce/I/A/D') | `skylark coupling [path] [--type EXT] [--local-prefix PREFIX] [--no-ignore] [--limit N]` |
| Tornhill hotspots (churn × complexity) | `skylark hotspots [path] [--since DATE] [--min-churn N] [--type EXT] [--skip-generated] [--no-ignore] [--limit N]` |
| Function-level call graph (fan-in/fan-out) | `skylark callgraph [path] [--type EXT] [--god-threshold N] [--limit N]` |
| Type-2 clone detection + partial block clones (renamed-identifier or duplicated block ≥ ~15 lines) | `skylark clones [path] [--min-lines N] [--threshold F] [--type EXT] [--no-normalize] [--limit N]` |

### Behavioural & historical analysis

| Task | Command |
| :--- | :--- |
| File co-change resonance (Jaccard coupling across git history) | `skylark resonance [path] [--since DATE] [--min-score F] [--min-count N] [--max-files N] [--limit N]` |
| Code half-life per file (exponential decay fit on blame ages) | `skylark half-life [path] [--since DATE] [--min-lines N] [--sort] [--limit N]` |
| Gini ownership concentration per file (bus-factor risk) | `skylark ownership [path] [--since DATE] [--min-commits N] [--limit N]` |
| Per-function churn: commit count, authors, half-life via blame | `skylark churn [path] [--type EXT] [--sort] [--min-commits N] [--since DATE] [--no-ignore] [--limit N]` |
| Semantic diff at symbol level (added/removed/modified with complexity) | `skylark diff [base_ref] [--type EXT] [--min-complexity-delta N]` |
| Go closure params shadowing outer params/receiver/results/locals | `skylark shadow [path] [--locals] [--include-testing] [--allow NAME] [--exclude GLOB] [--skip-generated] [--limit N]` |
| Dead code: functions with no internal callers (candidates only) | `skylark deadcode [path] [--type EXT] [--include-exported] [--limit N]` |
| Test coverage **from instrumented reports** (lcov c8/nyc/llvm-cov/tarpaulin/pytest, Go cover profile) — never estimated | `skylark coverage [path] [--report FILE] [--limit N]` |

### Graph-theoretic analysis

| Task | Command |
| :--- | :--- |
| PageRank over import graph (architecturally load-bearing files) | `skylark rank [path] [--type EXT] [--damping F] [--limit N] [--pkg-graph]` |
| Trophic height + incoherence (layering conformance) | `skylark trophic [path] [--type EXT] [--limit N] [--pkg-graph]` |
| Package/crate dependency graph from manifests | `skylark pkg-graph [path] [--type cargo\|go\|node\|python] [--external] [--limit N]` |

### Security & quality

| Task | Command |
| :--- | :--- |
| Scan for hardcoded credentials / API keys | `skylark secrets [path] [--no-ignore] [--limit N]` |
| Static rule-based pattern checker | `skylark lint [path...] [--type EXT] [--severity LEVEL] [--rule ID] [--limit N]` |

## Output format

All output is NDJSON — one JSON object per line. Every command ends with a `meta` line:

```json
{"schema":"skylark","schema_version":"1","type":"meta","data":{"count":N,"truncated":false,"duration_ms":N}}
```

Always check `meta.truncated`. If `true`, narrow the query or raise `--limit`.

## Event types quick reference

| Command | Event type(s) |
| :--- | :--- |
| `search` | `search.file`, `search.match` |
| `grep` | `grep.match` |
| `show` | `show.file` |
| `context` | `context.line` |
| `outline` | `outline.symbol` |
| `changed` | `changed.file`, `changed.conflict` |
| `history` | `history.commit` |
| `blast-radius` | `blast-radius.definition`, `blast-radius.reference` |
| `changed-symbols` | `changed-symbols.symbol` |
| `complexity` | `complexity.fn` |
| `entropy` | `entropy.file` |
| `imports` | `imports.statement` |
| `coupling` | `coupling.package` |
| `hotspots` | `hotspots.file` |
| `callgraph` | `callgraph.node`, `callgraph.edge` |
| `clones` | `clone.pair` |
| `resonance` | `resonance.pair` |
| `half-life` | `halflife.file` |
| `rank` | `rank.file` |
| `trophic` | `trophic.node`, `trophic.summary` |
| `pkg-graph` | `pkg-graph.edge` |
| `ownership` | `ownership.file` |
| `churn` | `churn.fn` |
| `diff` | `diff.added`, `diff.removed`, `diff.modified` |
| `shadow` | `shadow.binding` |
| `deadcode` | `deadcode.fn` |
| `coverage` | `coverage.file`, `coverage.fn`, `coverage.summary` |
| `secrets` | `secrets.match` |
| `lint` | `lint.finding`, `lint.summary` |
| `doctor` | `doctor.check`, `doctor.summary` |

## Rules

- Invoke `skylark` through PATH, or use the full path configured by `SKYLARK_BIN` when PATH resolution is unavailable.
- Prefer `skylark search <q>` (path mode, reads no files) before `skylark search <q> --content`.
- After `search` finds files, use `skylark outline` to map symbols before reading full content.
- Check `meta.truncated` on every response — if `true`, narrow the query or raise `--limit`.
- `skylark blast-radius <symbol>` emits `blast-radius.definition` (tree-sitter) then `blast-radius.reference` (rg).
- `skylark changed-symbols` uses tree-sitter for supported languages; rg fallback otherwise.
- `skylark changed` emits `changed.conflict` immediately after each conflicted `changed.file`.
- `skylark trophic` always emits a `trophic.summary` record before `meta`.
- `skylark imports` uses package-level nodes for Go (directory = node); file-level for all other languages.
- Set `SKYLARK_DEBUG=1` to emit `debug.command` traces before/after each rg/git subprocess call.
- `skylark rank --pkg-graph` and `skylark trophic --pkg-graph` use Cargo/go.mod/package.json manifests instead of `use` statements — gives meaningful architecture signal for Rust workspaces.
- `skylark coverage` *ingests* your language's coverage report (lcov from c8/nyc/llvm-cov/tarpaulin/pytest, Go cover profile) — it never runs tests or estimates a percentage. Without a report it emits a `warning` naming the native command to use; `--report FILE` parses one explicitly. `coverage.summary` is line-based ground truth, so "no report" must not be read as "untested".
- `skylark shadow` is Go-only and covers function-scoped bindings, not package-level names. `inner_kind` is `closure_param`, `closure_result` or (with `--locals`) `local`; `outer_kind` is `param`, `receiver`, `result`, `closure_param`, `closure_result` or `local`. Testing params (`*testing.T`/`B`/`F`, `testing.TB`) shadowing a same-typed outer binding are skipped unless `--include-testing`.
- `skylark deadcode` always emits a `warning` noting reflection/FFI false positives before `meta`. Functions referenced as values (`Value: newFailer`) count as used; `pub`, `export` and Go-exported names are skipped unless `--include-exported`.
- `skylark pkg-graph` edges have `kind`: `"workspace"` (same-repo), `"external"` (registry), or `"dev"` (dev-only). Default omits external deps; use `--external` to include them. Nodes are manifest directories (`.` for the root); a single crate or module has no internal edges.
- `skylark clones` ignores fingerprints shared by more than 64 functions (idioms such as error returns), so large families of identical boilerplate are not reported pairwise.
- `skylark outline` lists Go `var`/`const`/`type` only at package level.
- `skylark skill` prints this document for the installed binary version.
- `--type` takes an rg type name (`go`, `rust`, `ts` — `ts` includes `.tsx`) or a bare extension (`tsx`, `rs`); an rg error surfaces as a `warning`.
- File discovery honours `.gitignore` (even outside git repos) and skips build output dirs (`dist/`, `build/`, `out/`, `target/`, `node_modules/`, …) by default; pass `--no-ignore` (secrets, churn, imports, coupling, hotspots) to include ignored files. Coverage-report discovery bypasses ignore rules on purpose (reports are gitignored artefacts).

## Reporting gaps

If a command fails, its output contradicts this document, or a workflow needs
something skylark can't answer: retry once, then open an issue at
https://github.com/BnJam/skylark/issues with the exact command, input and output.
