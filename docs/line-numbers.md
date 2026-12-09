# Line Number Contract

All line numbers emitted by skylark commands are **1-indexed**. All ranges are **inclusive on both ends**.

## Contract

- `line: N` means the Nth line of the file, where the first line is `line: 1`.
- `start_line: S, end_line: E` means lines S through E inclusive.
- `show path:1-3` returns lines 1, 2, and 3.
- `context path:10` with `-C 2` returns lines 8–12, each tagged with its 1-indexed line number.

## Audit (2026-05-28)

| Subcommand | Field(s) | Source | Status |
| :--- | :--- | :--- | :--- |
| `show` | `start_line` | `(rs - 1)` 0→1 conversion on slice | ✅ 1-indexed |
| `context` | `line` | `start_line + i`, `start_line` is `target.saturating_sub(ctx).max(1)` | ✅ 1-indexed |
| `outline` | `start_line`, `end_line` | `TsSymbol.start_line` documented `// 1-indexed` in `ts.rs` | ✅ 1-indexed |
| `blast-radius` | `start_line`, `end_line`, `line` | `TsSymbol` + `RgMatch.line` | ✅ 1-indexed |
| `grep` | `line` | `RgMatch.line` from rg `line_number` (rg is 1-indexed) | ✅ 1-indexed |
| `search` | `line` | `RgMatch.line` | ✅ 1-indexed |
| `changed-symbols` | `line` | `TsSymbol.start_line` + `RgMatch.line` | ✅ 1-indexed |
| `complexity` | `start_line`, `end_line` | `TsSymbol` | ✅ 1-indexed |
| `callgraph` | `line` | `TsSymbol.start_line` | ✅ 1-indexed |
| `deps` | `line` | `RgMatch.line` | ✅ 1-indexed |
| `imports` | — | no line numbers emitted | ✅ N/A |

No off-by-one bugs found. The tree-sitter integration in `ts.rs` stores `start_line` and `end_line`
as 1-indexed (`node.start_position().row + 1`); the `symbols_in_range` filter treats its
`[start_line, end_line]` bounds as 1-indexed inclusive, consistent with the contract.
