#!/usr/bin/env bats
# Regression tests: gitignored build output (dist/) must be excluded from
# structural commands by default, with an explicit --no-ignore opt-in.
# Field feedback from an agent session: phantom dist/ packages in `coupling`
# and double-counted functions in `coverage` produced wrong conclusions.

load helpers

setup_file() {
    bash "$(dirname "$BATS_TEST_FILENAME")/../setup-fixture.sh" "$BATS_FILE_TMPDIR"
    # Build-output copy: gitignored dist/ mirrors committed sources.
    # dist files are force-added to git so `churn` (history-driven) can see
    # them under --no-ignore while the collector still excludes them by default.
    mkdir -p "$BATS_FILE_TMPDIR/dist/src" "$BATS_FILE_TMPDIR/dist/web"
    cp "$BATS_FILE_TMPDIR/src/lib.rs" "$BATS_FILE_TMPDIR/dist/src/lib.rs"
    cp "$BATS_FILE_TMPDIR/web/index.ts" "$BATS_FILE_TMPDIR/dist/web/index.ts"
    echo "dist" > "$BATS_FILE_TMPDIR/.gitignore"
    git -C "$BATS_FILE_TMPDIR" add .gitignore
    git -C "$BATS_FILE_TMPDIR" add -f dist
    git -C "$BATS_FILE_TMPDIR" commit --quiet -m "chore: gitignore dist, track build output copy"
}

# ---------------------------------------------------------------------------
# churn
# ---------------------------------------------------------------------------
@test "churn: excludes gitignored dist/" {
    cd "$BATS_FILE_TMPDIR"
    run "$SKYLARK" churn . --limit 200
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    ! echo "$output" | grep -q "dist/src/lib.rs"
}

@test "churn: --no-ignore includes dist/" {
    cd "$BATS_FILE_TMPDIR"
    run "$SKYLARK" churn . --limit 200 --no-ignore
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    echo "$output" | grep -q "dist/src/lib.rs"
}

# ---------------------------------------------------------------------------
# imports / coupling
# ---------------------------------------------------------------------------
@test "imports: excludes gitignored dist/" {
    run "$SKYLARK" imports "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    ! echo "$output" | grep -q "dist/src/lib.rs"
}

@test "imports: --no-ignore includes dist/" {
    run "$SKYLARK" imports "$BATS_FILE_TMPDIR" --no-ignore
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    echo "$output" | grep -q "dist/web/index.ts"
}

@test "coupling: no phantom dist/ packages" {
    run "$SKYLARK" coupling "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    ! echo "$output" | grep -q '"path":"[^"]*dist/'
}

# ---------------------------------------------------------------------------
# clones
# ---------------------------------------------------------------------------
@test "clones: excludes gitignored dist/ (no phantom same-file pairs)" {
    run "$SKYLARK" clones "$BATS_FILE_TMPDIR" --type rust --min-lines 5
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    ! echo "$output" | grep -q "dist/"
}
