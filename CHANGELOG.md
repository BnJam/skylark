# Changelog

All notable changes to skylark are documented here. Format follows [Keep a Changelog](https://keepachangelog.com).

## [0.2.0] - 2026-12-10

### Added
- `shadow`: Go closure parameters (and, with `--locals`, locals) shadowing outer bindings.

## [0.1.2] - 2026-12-10

### Changed
- `lint` takes several paths.
- Go and Rust structs have kind `struct` (was `class`).

### Fixed
- `changed-symbols` reports symbols whose body changed, not only those whose first line did; pure deletions count.

## [0.1.1] - 2026-12-09

### Added
- `skylark skill` prints the embedded agent skill for the installed version.
- `hotspots --skip-generated`.
- Subcommand descriptions in `skylark --help`.

### Fixed
- `clones` scales to large repos: one parse per file, fingerprints shared by >64 functions no longer seed pairs.
- `callgraph`/`deadcode` recognise Go and TS generic signatures; the brace scanner skips strings, comments and signature braces (`interface{}`).
- `deadcode` counts functions passed as values as used, skips `pub`/`export` definitions, Rust `#[test]`, `.test.`/`.spec.` files and React lifecycle methods.
- `hotspots` no longer compiles a regex per line.
- `secrets` GitLab pattern matches only real token prefixes.
- `pkg-graph` handles a single crate or module, names root manifests `.`, links local Go modules by directory, and says when manifests exist but no edges do.
- `imports`/`lint` no longer warn once per absent language.
- `outline` lists Go `var`/`const`/`type` only at package level.
- `doctor` ends with a `meta` line.

## [0.1.0] - 2026-12-09

Initial public release: 30 subcommands across navigation, structural, behavioural,
graph-theoretic and security/quality analysis, emitting NDJSON. See the README.
