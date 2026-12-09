#!/usr/bin/env bash
set -euo pipefail

# Process a single file: print line count and first line.
process() {
    local file="$1"
    if [[ ! -f "$file" ]]; then
        echo "ERROR: file not found: $file" >&2
        return 1
    fi
    local lines
    lines=$(wc -l < "$file")
    local first
    first=$(head -n1 "$file")
    echo "lines=$lines first=$first"
}

# Main entry point.
main() {
    if [[ $# -eq 0 ]]; then
        echo "usage: process.sh <file>..." >&2
        exit 1
    fi
    for f in "$@"; do
        process "$f"
    done
}

main "$@"
