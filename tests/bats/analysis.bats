#!/usr/bin/env bats
# Tests for: entropy, coupling, imports, pkg-graph

load helpers

SKYLARK_REPO="$(cd "$(dirname "$BATS_TEST_FILENAME")/../.." && pwd)"

setup_file() {
    bash "$(dirname "$BATS_TEST_FILENAME")/../setup-fixture.sh" "$BATS_FILE_TMPDIR"
}

# ---------------------------------------------------------------------------
# entropy
# ---------------------------------------------------------------------------
@test "entropy: computes entropy for fixture files" {
    run "$SKYLARK" entropy "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "entropy.file"
}

# ---------------------------------------------------------------------------
# coupling
# ---------------------------------------------------------------------------
@test "coupling: runs against fixture" {
    run "$SKYLARK" coupling "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "coupling.package"
}

# ---------------------------------------------------------------------------
# imports
# ---------------------------------------------------------------------------
@test "imports: finds import statements" {
    run "$SKYLARK" imports "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "imports.statement"
}

@test "imports: missing path uses cwd (exits 0)" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' imports"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}

# ---------------------------------------------------------------------------
# pkg-graph
# ---------------------------------------------------------------------------
@test "pkg-graph: finds workspace edges in skylark Cargo workspace" {
    run "$SKYLARK" pkg-graph "$SKYLARK_REPO" --type cargo
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "pkg-graph.edge"
}

@test "pkg-graph: workspace edges have kind=workspace" {
    run "$SKYLARK" pkg-graph "$SKYLARK_REPO" --type cargo
    [ "$status" -eq 0 ]
    # All edges without --external should be workspace kind
    echo "$output" | grep '"type":"pkg-graph.edge"' | while IFS= read -r line; do
        echo "$line" | grep -q '"kind":"workspace"'
    done
}

@test "pkg-graph: emits warning for directory with no manifests" {
    run "$SKYLARK" pkg-graph "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    echo "$output" | grep -q '"type":"warning"'
}

@test "pkg-graph: --external includes third-party deps" {
    run "$SKYLARK" pkg-graph "$SKYLARK_REPO" --type cargo --external
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "pkg-graph.edge"
    # Should see external edges (serde, anyhow, etc.)
    echo "$output" | grep '"pkg-graph.edge"' | grep -q '"kind":"external"'
}

@test "pkg-graph: rank --pkg-graph runs without error" {
    run "$SKYLARK" rank "$SKYLARK_REPO" --pkg-graph
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}

@test "pkg-graph: trophic --pkg-graph emits trophic.summary" {
    run "$SKYLARK" trophic "$SKYLARK_REPO" --pkg-graph
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "trophic.summary"
}
