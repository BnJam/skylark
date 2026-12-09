#!/usr/bin/env bash
set -euo pipefail

# Usage: setup-fixture.sh <dest-dir>
# Creates a self-contained git repo at <dest-dir> with fixture source files
# and 4 commits establishing co-change history.

DEST="${1:?usage: setup-fixture.sh <dest-dir>}"
FIXTURE_DIR="$(cd "$(dirname "$0")/fixture" && pwd)"

# Copy fixture files into destination
mkdir -p \
    "$DEST/src" \
    "$DEST/app" \
    "$DEST/lib" \
    "$DEST/web" \
    "$DEST/data" \
    "$DEST/scripts" \
    "$DEST/config"

cp "$FIXTURE_DIR/src/lib.rs"         "$DEST/src/lib.rs"
cp "$FIXTURE_DIR/src/util.rs"        "$DEST/src/util.rs"
cp "$FIXTURE_DIR/app/main.go"        "$DEST/app/main.go"
cp "$FIXTURE_DIR/app/config.go"      "$DEST/app/config.go"
cp "$FIXTURE_DIR/lib/utils.py"       "$DEST/lib/utils.py"
cp "$FIXTURE_DIR/web/index.ts"       "$DEST/web/index.ts"
cp "$FIXTURE_DIR/data/helper.rb"     "$DEST/data/helper.rb"
cp "$FIXTURE_DIR/scripts/process.sh" "$DEST/scripts/process.sh"
cp "$FIXTURE_DIR/config/example.env" "$DEST/config/example.env"

# Coverage reports (instrumented artefacts consumed by `skylark coverage`)
mkdir -p "$DEST/coverage"
cp "$FIXTURE_DIR/coverage/lcov.info" "$DEST/coverage/lcov.info"
cp "$FIXTURE_DIR/coverage.out"       "$DEST/coverage.out"

# Initialise git repo
git -C "$DEST" init --quiet
git -C "$DEST" checkout --quiet -b main
git -C "$DEST" config user.email "test@skylark-test.local"
git -C "$DEST" config user.name  "Skylark Test"

# Commit 1: add all files
git -C "$DEST" add .
git -C "$DEST" commit --quiet -m "init: add all fixture files"

# Commit 2: co-change src/lib.rs + lib/utils.py
echo "" >> "$DEST/src/lib.rs"
echo "" >> "$DEST/lib/utils.py"
git -C "$DEST" add src/lib.rs lib/utils.py
git -C "$DEST" commit --quiet -m "chore: blank line in lib.rs and utils.py"

# Commit 3: co-change app/main.go + app/config.go
echo "" >> "$DEST/app/main.go"
echo "" >> "$DEST/app/config.go"
git -C "$DEST" add app/main.go app/config.go
git -C "$DEST" commit --quiet -m "chore: blank line in main.go and config.go"

# Commit 4: second co-change src/lib.rs + lib/utils.py
echo "// v2" >> "$DEST/src/lib.rs"
echo "# v2"  >> "$DEST/lib/utils.py"
git -C "$DEST" add src/lib.rs lib/utils.py
git -C "$DEST" commit --quiet -m "chore: v2 marker in lib.rs and utils.py"
