#!/usr/bin/env bash
# Skylark install — builds the Rust binary and installs it to a user-selectable prefix.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -n "${SKYLARK_INSTALL_DIR:-}" ]]; then
    INSTALL_DIR="$SKYLARK_INSTALL_DIR"
elif [[ -n "${HOME:-}" ]]; then
    INSTALL_DIR="$HOME/.local/bin"
else
    INSTALL_DIR=""
fi

usage() {
    cat <<'EOF'
Usage: bash install.sh [--prefix DIR]

Build and install Skylark from this checkout. The default prefix is
$HOME/.local/bin (or SKYLARK_INSTALL_DIR when set).
EOF
}

while (($# > 0)); do
    case "$1" in
        --prefix)
            if (($# < 2)); then
                echo "error: --prefix requires a directory" >&2
                exit 2
            fi
            INSTALL_DIR="$2"
            shift 2
            ;;
        --prefix=*)
            INSTALL_DIR="${1#*=}"
            shift
            ;;
        --help|-h)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [[ -z "$INSTALL_DIR" ]]; then
    echo "error: set HOME or SKYLARK_INSTALL_DIR, or pass --prefix" >&2
    exit 1
fi

echo "Building Skylark (release)…"
cargo build --release --locked -p skylark --manifest-path "$SCRIPT_DIR/Cargo.toml"

echo "Installing Skylark to $INSTALL_DIR"
mkdir -p "$INSTALL_DIR"
cp "$SCRIPT_DIR/target/release/skylark" "$INSTALL_DIR/skylark"
chmod 755 "$INSTALL_DIR/skylark"

echo ""
echo "Done. Verify with:"
echo "  $INSTALL_DIR/skylark --help"
echo "  $INSTALL_DIR/skylark show README.md"
if [[ ":${PATH}:" != *":${INSTALL_DIR}:"* ]]; then
    echo ""
    echo "Add this directory to PATH to invoke Skylark as: skylark"
    echo "  export PATH=\"$INSTALL_DIR:\$PATH\""
fi
