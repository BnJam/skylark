# Skylark and prior art: how code-quality tooling approaches the same problems

*Discovery record, September 2026. Purpose: awareness of prior art — skylark is not trying to be "SonarQube". Compiled from web research + in-repo verification against skylark's source and a jscpd benchmark.*

## Executive summary

1. **Every major incumbent is a dashboard/product; skylark is a signal stream.** SonarQube, CodeScene, NDepend, Code Climate and SIG all exist to produce human-facing dashboards, quality gates and ratings. Skylark emits NDJSON consumed by agents — the consumption model is the structural differentiator, more than any individual metric.
2. **Instrumented vs heuristic coverage:** the entire industry ingests coverage from *instrumentation* (JaCoCo, cobertura, NYC, go test). Skylark originally shipped a unique-in-prior-art name-matching heuristic; as of 2026-09-24 skylark follows the industry pattern instead — it ingests instrumented reports (lcov, Go cover profile) and never estimates.
3. **Complexity:** skylark computes plain cyclomatic; Sonar deliberately moved to Cognitive Complexity (Campbell 2018) because cyclomatic conflates nesting with path count. Skylark's tree-sitter cyclomatic is a "good enough, polyglot" choice — prior art is deeper per-language.
4. **Clones:** skylark's k-gram winnowing + type-2 normalization sits between PMD CPD (token hash streams) and jscpd (per-language tokenizers). Research-grade tools (SourcererCC, Deckard) go further on type-3 but are heavyweight. Skylark's block-clone detection via k-gram chaining is conceptually adjacent to jscpd's fuzzy-duplicate work.
5. **Churn×complexity hotspots** are direct lineage of Tornhill, *Your Code as a Crime Scene* (2012) and CodeScene. CodeScene adds X-Ray, composite code health, and change-coupling visualization; skylark's `resonance` is essentially CodeScene's change coupling with Jaccard weighting.
6. **Uncle Bob metrics** (Ca/Ce/I/A/D′) were implemented in JDepend 20+ years ago and live on in NDepend/JArchitect. Skylark is not novel here — just polyglot and streaming.
7. **PageRank over code** is established prior art — NDepend ships it (https://blog.ndepend.com/why-ndepend-uses-googles-page-rank/). Skylark's `rank` is novel in framing, not idea. `trophic` (food-web math on import graphs) is genuinely unusual in tooling.
8. **Secrets:** gitleaks/trufflehog are the modern baseline; TruffleHog's edge is live verification of 800+ secret types. Benchmarks put pattern+entropy scanners at ~46% precision / 88% recall (https://bradreaves.net/publication/bcrw23/bcrw23.pdf) — noise is the genre's norm, but skylark lacks verification and history scanning.
9. **AI code reviewers** (Greptile, CodeRabbit, Graphite Diamond, CodeAnt, Qodo, Cursor BugBot) are skylark's real 2025–26 competitive neighborhood: LLM judgement on a codebase index. Skylark's plausible role is *deterministic metric supply line* to that class of agents, not a rival reviewer.
10. **Polyglot strategy:** SQ = per-language ANTLR analyzers + ingested third-party data; Semgrep = tree-sitter CST → custom AST, per-language engines but rule-polyglot; skylark = tree-sitter everywhere, accepting fidelity loss for zero-config breadth — closer in spirit to Semgrep OSS than to SQ.

## Comparison table

| Skylark capability | Closest prior art | How prior art does it | Key difference |
|---|---|---|---|
| `churn` (per-function) | CodeScene X-Ray | Git history + complexity → churned functions, age, refactoring targets | CodeScene adds code-health synthesis + visuals; skylark adds fitted half-life decay + NDJSON |
| `resonance` (co-change) | CodeScene change / temporal coupling | Files changing together = logical dependency | Same math core; CodeScene visualizes it, skylark weights by Jaccard and streams it |
| `hotspots` | CodeScene hotspots | churn × complexity per file | skylark scores `churn × max_cyclomatic`; CodeScene uses a composite "code health" |
| `complexity` | SonarQube cyclomatic/cognitive | per-language analyzer metrics | skylark: tree-sitter polyglot cyclomatic only; SQ adds cognitive + nesting-aware variants |
| `clones` | PMD CPD, jscpd (token); SourcererCC (token index); Deckard (AST+LSH) | token streams / inverted index / LSH | skylark: winnowing + type-2 normalization + block chaining; cheaper, lower type-3 fidelity |
| `deadcode` | knip (TS), vulture (py), staticcheck (go) | resolver-aware dead export/function analysis | their per-language precision vs skylark's polyglot callgraph |
| `coverage` | industry: ingested instrumented reports (JaCoCo, cobertura, nyc, go test) | coverage providers run tests, tool ingests results | skylark now does the same (lcov + Go profile); before 2026-09-24 skylark used a unique name-matching heuristic |
| `coupling`/`pkg-graph` | JDepend, NDepend, Lattix/Structure101 DSM | Uncle Bob metrics over type graphs, dependency matrices, rule engines | skylark cross-language + streaming; no rule engine/DSM |
| `rank` | NDepend PageRank | PageRank over dependency graph | same algorithm family; NDepend richer per-type granularity |
| `trophic` | ecological network analysis (Ecopath-style) | food-web trophic levels | niche/novel application to static import graphs |
| `secrets` | gitleaks, TruffleHog | regex + entropy; TruffleHog verifies live | skylark lacks live verification + full-history scanning |
| `callgraph`/`blast-radius` | SciTools Understand, NDepend affected-types | language-grade full call graphs / dependency closure | skylark: fast polyglot heuristics |
| `changed-symbols` | CodeScene delta analysis | symbol-level diff per commit is rare in CI scanners | skylark's per-commit symbol diff is unusual |

## SonarQube specifics

- **Model:** quality profiles (rule sets), quality gates on *new* code ("Clean as You Code"), A–E ratings per Reliability/Security/Maintainability. ~700+ rules per language in commercial analyzers; Community covers a dozen core languages. https://docs.sonarsource.com/sonarqube-server/2025.1/
- **Cognitive Complexity** (Campbell et al., 2018 white paper): increments per control flow, extra nesting penalty; gates default cognitive ≤15, cyclomatic ≤20 per function. https://community.sonarsource.com/t/difference-between-cognitive-cyclomatic-complexity-quality-gate-and-rule/25558
- **Duplication (CPD):** token-based with per-language tokenizers; 9.x unified the engine across languages; min duplicated-token tuning is tier-dependent.
- **Coverage:** strictly *imported* third-party reports (JaCoCo, cobertura, gcovr, …). Sonar computes no coverage itself — this is why skylark's test-free heuristic coverage has no SQ counterpart.
- **Security:** commercial taint/dataflow engines (source→sink). Nothing equivalent in skylark's surface.
- **2025–26 direction:** AI Code Assurance (gating AI-generated code), AI CodeFix, and an **official SonarQube MCP Server** exposing analysis as tools to agents (https://github.com/SonarSource/sonarqube-mcp-server, https://www.sonarsource.com/products/sonarqube/mcp-server) — direct evidence that "code intelligence delivered to agents" is where the incumbents are heading too.

## The agent-middleware note (post-research chase-down)

MCP is emerging as the standard transport for exactly this integration. The official SonarQube MCP Server exposes quality-gate status, metrics, metrics-history, and on-demand snippet scanning to MCP-compatible agents (Copilot, Cursor, OpenCode, CLI agents). For skylark this reframes the competitive question: the differentiator is not competing with Sonar inside MCP, but *being the deterministic local signal source* agents reach for when no server exists or when they need churn/history/structural signals Sonar does not compute (change coupling, half-life, trophic influence, blast radius per commit).

## Chase-down findings (verified in-repo / locally, September 2026)

1. **D′ formula — settled.** `crates/coupling/src/lib.rs` computes raw `distance = (abstractness + instability - 1.0).abs()` rounded to 4dp — the canonical Martin/JDepend `D = |A + I − 1|`, *not* NDepend's variant and *not* the `D′ = D·√2` variant. Zone labels (main_sequence / pain / uselessness) bucket I and A at 0.3/0.7 cutoffs. Worth a one-line doc note if the zones are ever audited against JDepend's defaults.
2. **Clones vs jscpd — benchmarked.** On skylark's own `crates/` (68 files, 10.6k lines): jscpd (default min-tokens 50) finds **62 exact clones = 5.6% duplicated lines**; `skylark clones crates --min-lines 6` finds **82 function-level pairs** in ~2.6s. Same order of magnitude for exact/token-level overlap, but jscpd is exact-token only — skylark additionally catches type-2 (renamed identifiers) and ≥~15-line partial block clones. Neither explodes in false positives on this repo; a larger cross-language benchmark would firm this up.
3. **Heuristic coverage vs ground truth — decision taken (2026-09-24): ingest, don't estimate.** Skylark's `coverage` no longer name-matches functions to test files. It now discovers and parses instrumented reports (lcov from c8/nyc/llvm-cov/tarpaulin/coverage.py, Go cover profile) — the industry-standard input pattern — and streams per-file/per-function coverage as NDJSON; multiple CI reports union-merge. Without a report it emits a warning naming the language's native coverage command. This turned skylark's least-calibrated claim into ground truth while keeping the agent-facing value: coverage data becomes available in the same NDJSON stream as every other signal, with native tests run at the agent's discretion.
4. **Agent-facing standards context — MCP confirmed as the vector.** See the section above; no skylark changes implied by this research.

## Where skylark sits

- **Unique-ish:** trophic-level ranking; NDJSON streaming as a first-class product artifact; function-level half-life fit; agent-supply framing. (Heuristic coverage was dropped 2026-09-24 in favour of instrumented-report ingestion.)
- **Ahead:** polyglot history/temporal analysis in a single static binary with zero config; honest-heuristic labeling.
- **Behind:** per-language fidelity (real resolvers vs tree-sitter), cognitive-complexity parity, clone type-3 recall, security depth (taint, history-wide secret scanning), dashboard/UX (deliberately out of scope for skylark).
