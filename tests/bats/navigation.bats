#!/usr/bin/env bats
# Tests for: search, grep, show, context

load helpers

setup_file() {
    bash "$(dirname "$BATS_TEST_FILENAME")/../setup-fixture.sh" "$BATS_FILE_TMPDIR"
}

# ---------------------------------------------------------------------------
# search (uses CWD — must cd into repo)
# ---------------------------------------------------------------------------
@test "search: finds files by path substring 'lib'" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' search lib"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "search.file"
}

@test "search: finds files by content with --content flag" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' search calculate --content"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "search.match"
}

@test "search: fuzzy content lines are ranked and include locations" {
    run bash -c "cd '$BATS_FILE_TMPDIR' && '$SKYLARK' search cclt --content --fuzzy-lines"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "search.match"
    echo "$output" | jq -e 'select(.type == "search.match") | select(.data.text | contains("calculate")) | select(.data.line > 0 and (.data.score | type == "number"))' >/dev/null
}

@test "search: fuzzy lines require content mode" {
    run "$SKYLARK" search cclt --fuzzy-lines
    [ "$status" -ne 0 ]
}

@test "search: missing query arg exits non-zero" {
    run "$SKYLARK" search
    [ "$status" -ne 0 ]
}

# ---------------------------------------------------------------------------
# grep
# ---------------------------------------------------------------------------
@test "grep: finds 'calculate' in fixture" {
    run "$SKYLARK" grep "calculate" "$BATS_FILE_TMPDIR"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "grep.match"
}

@test "grep: missing pattern arg exits non-zero" {
    run "$SKYLARK" grep
    [ "$status" -ne 0 ]
}

# Regression: multiple positional paths used to be rejected by clap, so a
# caller sweeping several directories at once got an error instead of results.
@test "grep: accepts multiple paths and emits exactly one meta line" {
    run "$SKYLARK" grep "return" \
        "$BATS_FILE_TMPDIR/src" "$BATS_FILE_TMPDIR/app" "$BATS_FILE_TMPDIR/lib"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "grep.match"
    [ "$(echo "$output" | jq -c 'select(.type == "meta")' | wc -l | tr -d ' ')" -eq 1 ]
}

@test "grep: multi-path count equals the sum of the single-path counts" {
    local total=0 n
    for d in src app lib; do
        n=$("$SKYLARK" grep "return" "$BATS_FILE_TMPDIR/$d" --limit 9999 \
            | jq -r 'select(.type == "meta") | .data.count')
        total=$((total + n))
    done
    [ "$total" -gt 0 ]

    run bash -c "'$SKYLARK' grep 'return' \
        '$BATS_FILE_TMPDIR/src' '$BATS_FILE_TMPDIR/app' '$BATS_FILE_TMPDIR/lib' \
        --limit 9999 | jq -r 'select(.type == \"meta\") | .data.count'"
    [ "$status" -eq 0 ]
    [ "$output" -eq "$total" ]
}

@test "grep: a missing path fails loudly rather than silently searching the rest" {
    run "$SKYLARK" grep "return" "$BATS_FILE_TMPDIR/src" "$BATS_FILE_TMPDIR/does-not-exist"
    [ "$status" -ne 0 ]
    [ -z "$(echo "$output" | jq -c 'select(.type == "grep.match")' 2>/dev/null)" ]
}

# ---------------------------------------------------------------------------
# show
# ---------------------------------------------------------------------------
@test "show: reads lib.rs" {
    run "$SKYLARK" show "$BATS_FILE_TMPDIR/src/lib.rs"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "show.file"
}

@test "show: non-existent file exits non-zero" {
    run "$SKYLARK" show "/nonexistent/file_$$.rs"
    [ "$status" -ne 0 ]
}

# ---------------------------------------------------------------------------
# context
# ---------------------------------------------------------------------------
@test "context: reads lines around lib.rs:5" {
    run "$SKYLARK" context "$BATS_FILE_TMPDIR/src/lib.rs:5"
    [ "$status" -eq 0 ]
    valid_ndjson_with_meta "$output"
    has_type "$output" "context.line"
}

@test "context: non-existent file exits non-zero" {
    run "$SKYLARK" context "/nonexistent/file_$$.rs:1"
    [ "$status" -ne 0 ]
}
