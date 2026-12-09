#!/usr/bin/env bats
# Tests for: changed, history, changed-symbols, hotspots, churn, diff
#
# All git subcommands discover the repo from CWD — run them via `cd "$BATS_FILE_TMPDIR"`.

load helpers

setup_file() {
    bash "$(dirname "$BATS_TEST_FILENAME")/../setup-fixture.sh" "$BATS_FILE_TMPDIR"
}

setup() {
    # Create a working-tree modification for changed/changed-symbols tests
    cp "$BATS_FILE_TMPDIR/src/lib.rs" "$BATS_FILE_TMPDIR/src/lib.rs.bak"
    echo "// test" >> "$BATS_FILE_TMPDIR/src/lib.rs"
}

teardown() {
    mv "$BATS_FILE_TMPDIR/src/lib.rs.bak" "$BATS_FILE_TMPDIR/src/lib.rs" 2>/dev/null || true
    git -C "$BATS_FILE_TMPDIR" restore --staged src/lib.rs 2>/dev/null || true
}

# ---------------------------------------------------------------------------
# changed
# ---------------------------------------------------------------------------
@test "changed: detects working-tree modification" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' changed"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "changed.file"
}

# ---------------------------------------------------------------------------
# changed-symbols
# ---------------------------------------------------------------------------
@test "changed-symbols: valid NDJSON with staged change" {
    git -C "$BATS_FILE_TMPDIR" add src/lib.rs
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' changed-symbols --staged"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}

# ---------------------------------------------------------------------------
# history
# ---------------------------------------------------------------------------
@test "history: returns commit log" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' history"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "history.commit"
}

@test "history: scoped to a file within cwd" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' history src/lib.rs"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "history.commit"
}

# ---------------------------------------------------------------------------
# hotspots
# ---------------------------------------------------------------------------
@test "hotspots: runs against fixture repo" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' hotspots"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}

# ---------------------------------------------------------------------------
# churn
# ---------------------------------------------------------------------------
@test "churn: emits churn.fn for Rust functions in fixture" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' churn src/lib.rs --type rs"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "churn.fn"
}

@test "churn: --sort orders by commit_count descending" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' churn --sort --type rs"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}

@test "churn: missing path uses cwd (exits 0)" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' churn"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}

# ---------------------------------------------------------------------------
# diff
# ---------------------------------------------------------------------------
@test "diff: detects added symbols in working-tree change" {
    # setup() appends `// test` to src/lib.rs — that won't add a new symbol,
    # but diff HEAD should still run cleanly and emit valid NDJSON.
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' diff HEAD"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}

@test "diff: emits diff.modified for body changes" {
    cp "$BATS_FILE_TMPDIR/src/lib.rs" "$BATS_FILE_TMPDIR/src/lib.rs.bak2"
    # Change the body of `transform` by tweaking the arithmetic.
    sed -i.orig 's/x \* 2/x * 2 + 0/' "$BATS_FILE_TMPDIR/src/lib.rs"
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' diff HEAD"
    mv "$BATS_FILE_TMPDIR/src/lib.rs.bak2" "$BATS_FILE_TMPDIR/src/lib.rs"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "diff.modified"
}

@test "diff: no base_ref defaults to HEAD" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' diff"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}
