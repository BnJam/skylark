#!/usr/bin/env bats
# Tests for: lint, secrets, clones, deadcode, shadow

load helpers

setup_file() {
    bash "$(dirname "$BATS_TEST_FILENAME")/../setup-fixture.sh" "$BATS_FILE_TMPDIR"
}

# ---------------------------------------------------------------------------
# lint
# ---------------------------------------------------------------------------
@test "lint: runs against fixture" {
    run "$SKYLARK" lint "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}

# ---------------------------------------------------------------------------
# secrets
# ---------------------------------------------------------------------------
@test "secrets: detects fake GitHub token in fixture" {
    run "$SKYLARK" secrets "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "secrets.match"
}

# ---------------------------------------------------------------------------
# clones
# ---------------------------------------------------------------------------
@test "clones: detects near-duplicate Rust functions" {
    run "$SKYLARK" clones "$BATS_FILE_TMPDIR" --type rust --min-lines 5
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "clone.pair"
}

# ---------------------------------------------------------------------------
# deadcode
# ---------------------------------------------------------------------------
@test "deadcode: runs against fixture and emits valid NDJSON" {
    run "$SKYLARK" deadcode "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
}

@test "deadcode: emits deadcode.fn records for fixture (scoped graph)" {
    # When scoped to just the fixture, exported symbols appear dead (no callers in scope).
    run "$SKYLARK" deadcode "$BATS_FILE_TMPDIR" --include-exported
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "deadcode.fn"
}

@test "deadcode: emits candidate warning" {
    run "$SKYLARK" deadcode "$BATS_FILE_TMPDIR" --include-exported
    [ "$status" -eq 0 ]
    echo "$output" | grep -q '"type":"warning"'
}

@test "deadcode: emits deadcode.summary record" {
    run "$SKYLARK" deadcode "$BATS_FILE_TMPDIR" --include-exported
    [ "$status" -eq 0 ]
    has_type "$output" "deadcode.summary"
}

# ---------------------------------------------------------------------------
# coverage (report ingestion, not estimation)
# ---------------------------------------------------------------------------
@test "coverage: ingests lcov + go reports from fixture" {
    run "$SKYLARK" coverage "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "coverage.file"
    has_type "$output" "coverage.fn"
    has_type "$output" "coverage.summary"
    echo "$output" | grep coverage.summary | jq -e '.data.coverage_pct > 0' >/dev/null
    echo "$output" | grep coverage.summary | jq -e '.data.formats | contains(["lcov"]) and contains(["go-profile"])' >/dev/null
}

@test "coverage: coverage_pct reflects instrumented lines (not name matching)" {
    run "$SKYLARK" coverage "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    # fixture: lcov src/lib.rs 2/3 lines + go app/main.go 2/5 statements = 4/8 = 50.0%
    echo "$output" | grep coverage.summary | jq -e '.data.coverage_pct == 50.0' >/dev/null
    echo "$output" | grep coverage.summary | jq -e '.data.fns_tested == 1 and .data.fns_total == 2' >/dev/null
}

@test "coverage: no report found emits guidance warning, no percentage" {
    run "$SKYLARK" coverage "$BATS_FILE_TMPDIR/web"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "warning"
    echo "$output" | grep warning | grep -q "no coverage report found"
    echo "$output" | grep -qv "coverage_pct"
}

@test "coverage: --report parses a single explicit report" {
    run "$SKYLARK" coverage --report "$BATS_FILE_TMPDIR/coverage/lcov.info"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "coverage.file"
    echo "$output" | grep coverage.summary | jq -e '.data.reports_found == 1 and .data.formats == ["lcov"]' >/dev/null
}


# ---------------------------------------------------------------------------
# shadow
# ---------------------------------------------------------------------------
@test "shadow: reports closure param shadowing, exempts testing t" {
    dir="$BATS_TEST_TMPDIR/shadow"
    mkdir -p "$dir"
    printf 'package x\nfunc F(ctx C) { g(func(ctx C) {}) }\nfunc TestF(t *testing.T) { t.Run("a", func(t *testing.T) {}) }\n' > "$dir/x.go"
    run "$SKYLARK" shadow "$dir"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "shadow.binding"
    [ "$(echo "$output" | jq -r 'select(.type == "meta") | .data.count')" -eq 1 ]
}
