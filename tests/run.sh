#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"

# Resolve SKYLARK_BIN
if [[ -z "${SKYLARK_BIN:-}" ]]; then
    if [[ -x "$REPO_ROOT/target/debug/skylark" ]]; then
        export SKYLARK_BIN="$REPO_ROOT/target/debug/skylark"
    else
        if ! command -v skylark >/dev/null 2>&1; then
            echo "ERROR: Skylark binary not found. Build it or set SKYLARK_BIN." >&2
            exit 1
        fi
        export SKYLARK_BIN="$(command -v skylark)"
    fi
fi

echo "Using skylark binary: $SKYLARK_BIN"

if ! command -v bats >/dev/null 2>&1; then
    echo "ERROR: bats is not in PATH." >&2
    echo "Install via: git clone https://github.com/bats-core/bats-core && sudo ./bats-core/install.sh /usr/local" >&2
    exit 1
fi

if ! command -v jq >/dev/null 2>&1; then
    echo "ERROR: jq is not in PATH (required by bats helpers)." >&2
    exit 1
fi

bats --tap "$REPO_ROOT/tests/bats/"*.bats
