#!/usr/bin/env bats
# Tests for: outline, complexity, callgraph, blast-radius

load helpers

setup_file() {
    bash "$(dirname "$BATS_TEST_FILENAME")/../setup-fixture.sh" "$BATS_FILE_TMPDIR"
}

# ---------------------------------------------------------------------------
# outline
# ---------------------------------------------------------------------------
@test "outline: maps symbols in fixture" {
    run "$SKYLARK" outline "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "outline.symbol"
}

@test "outline: missing path arg uses cwd (exits 0)" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' outline"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}

# ---------------------------------------------------------------------------
# complexity
# ---------------------------------------------------------------------------
@test "complexity: analyses fixture" {
    run "$SKYLARK" complexity "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "complexity.fn"
}

@test "complexity: missing path uses cwd (exits 0)" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' complexity"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}

# ---------------------------------------------------------------------------
# callgraph
# ---------------------------------------------------------------------------
@test "callgraph: builds call graph for Rust files" {
    run "$SKYLARK" callgraph "$BATS_FILE_TMPDIR" --type rust
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "callgraph.node"
}

@test "callgraph: emits edges for inter-function calls" {
    run "$SKYLARK" callgraph "$BATS_FILE_TMPDIR" --type rust
    [ "$status" -eq 0 ]
    has_type "$output" "callgraph.edge"
}

# ---------------------------------------------------------------------------
# blast-radius
# ---------------------------------------------------------------------------
@test "blast-radius: finds definition of 'calculate'" {
    run "$SKYLARK" blast-radius calculate --path "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "blast-radius.definition"
}

@test "blast-radius: missing symbol arg exits non-zero" {
    run "$SKYLARK" blast-radius
    [ "$status" -ne 0 ]
}
