#!/usr/bin/env bash
# Shared helpers for all skylark bats tests.

REPO_ROOT="$(cd "$(dirname "${BATS_TEST_FILENAME}")/../.." && pwd)"
if [[ -n "${SKYLARK_BIN:-}" ]]; then
    SKYLARK="$SKYLARK_BIN"
elif [[ -x "$REPO_ROOT/target/debug/skylark" ]]; then
    SKYLARK="$REPO_ROOT/target/debug/skylark"
else
    SKYLARK="$(command -v skylark)"
fi

# valid_ndjson_with_meta <output>
# Asserts every non-empty line is valid JSON and that the last non-empty line
# has type "meta". Fails the current bats test if not.
valid_ndjson_with_meta() {
    local output="$1"
    local last_non_empty=""
    while IFS= read -r line; do
        [[ -z "$line" ]] && continue
        if ! echo "$line" | jq -e . >/dev/null 2>&1; then
            echo "invalid JSON line: $line" >&2
            return 1
        fi
        last_non_empty="$line"
    done <<< "$output"

    if [[ -z "$last_non_empty" ]]; then
        echo "output was empty" >&2
        return 1
    fi

    local t
    t=$(echo "$last_non_empty" | jq -r '.type' 2>/dev/null)
    if [[ "$t" != "meta" ]]; then
        echo "last non-empty line type='$t', expected 'meta'" >&2
        return 1
    fi
    return 0
}

# valid_ndjson <output>
# Asserts every non-empty line is valid JSON (does not require meta as last line).
valid_ndjson() {
    local output="$1"
    while IFS= read -r line; do
        [[ -z "$line" ]] && continue
        if ! echo "$line" | jq -e . >/dev/null 2>&1; then
            echo "invalid JSON line: $line" >&2
            return 1
        fi
    done <<< "$output"
    return 0
}

# has_type <output> <type_value>
# Returns 0 if at least one line in <output> has .type == <type_value>.
has_type() {
    local output="$1"
    local expected_type="$2"
    echo "$output" | jq -e --arg t "$expected_type" 'select(.type == $t)' >/dev/null 2>&1
}
