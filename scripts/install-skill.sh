#!/usr/bin/env bash
# install-skill.sh — Install skylark's SKILL.md to agent skill directories
#
# Usage:
#   ./install-skill.sh [OPTIONS]
#
# Options:
#   --all              Install to all standard locations (default)
#   --codex            Install to ~/.codex/skills/skylark/
#   --claude           Install to ~/.claude/skills/skylark/
#   --pi               Install to ~/.pi/agent/skills/skylark/
#   --opencode         Install to ~/.opencode/skills/skylark/
#   --uninstall        Remove SKILL.md from all standard locations
#   --status           Show which locations have the skill installed
#   -h, --help         Show this help message
#
# Examples:
#   ./install-skill.sh                    # Install to all locations
#   ./install-skill.sh --codex --claude     # Install to specific locations
#   ./install-skill.sh --status           # Check installation status
#   ./install-skill.sh --uninstall        # Remove from all locations

set -euo pipefail

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

# Find the script's directory and repo root
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
SKILL_SOURCE="${REPO_ROOT}/skills/skylark/SKILL.md"

# Standard installation locations (agent:path pairs)
LOCATIONS=(
    "codex:${HOME}/.codex/skills/skylark"
    "claude:${HOME}/.claude/skills/skylark"
    "pi:${HOME}/.pi/agent/skills/skylark"
    "opencode:${HOME}/.config/opencode/skills/skylark"
)

# Parse arguments
INSTALL_ALL=false
INSTALL_TARGETS=()
UNINSTALL=false
STATUS=false

show_help() {
    head -n 25 "${BASH_SOURCE[0]}" | tail -n 23
}

for arg in "$@"; do
    case "$arg" in
        --all)
            INSTALL_ALL=true
            ;;
        --codex)
            INSTALL_TARGETS+=("codex")
            ;;
        --claude)
            INSTALL_TARGETS+=("claude")
            ;;
        --pi)
            INSTALL_TARGETS+=("pi")
            ;;
        --opencode)
            INSTALL_TARGETS+=("opencode")
            ;;
        --uninstall)
            UNINSTALL=true
            ;;
        --status)
            STATUS=true
            ;;
        -h|--help)
            show_help
            exit 0
            ;;
        *)
            echo -e "${RED}Error: Unknown option '$arg'${NC}" >&2
            show_help
            exit 1
            ;;
    esac
done

# Default to --all if no specific targets and not uninstall/status
if [[ ${#INSTALL_TARGETS[@]} -eq 0 ]] && ! $INSTALL_ALL && ! $UNINSTALL && ! $STATUS; then
    INSTALL_ALL=true
fi

# Check if SKILL.md exists
if [[ ! -f "$SKILL_SOURCE" ]]; then
    echo -e "${RED}Error: SKILL.md not found at ${SKILL_SOURCE}${NC}" >&2
    echo "Expected location: ${SKILL_SOURCE}" >&2
    exit 1
fi

# Helper to get path for an agent
get_path() {
    local agent="$1"
    for loc in "${LOCATIONS[@]}"; do
        local a="${loc%%:*}"
        local p="${loc#*:}"
        if [[ "$a" == "$agent" ]]; then
            echo "$p"
            return 0
        fi
    done
    return 1
}

# Helper to get all agent names
get_all_agents() {
    for loc in "${LOCATIONS[@]}"; do
        echo "${loc%%:*}"
    done
}

show_status() {
    echo -e "${BLUE}Skylark skill installation status:${NC}"
    echo ""
    for agent in $(get_all_agents); do
        target_dir=$(get_path "$agent")
        target_file="${target_dir}/SKILL.md"
        if [[ -f "$target_file" ]]; then
            echo -e "  ${GREEN}✓${NC} ${agent}: ${target_file}"
        else
            echo -e "  ${YELLOW}✗${NC} ${agent}: ${target_file} ${RED}(not installed)${NC}"
        fi
    done
    echo ""
}

install_skill() {
    local agent="$1"
    local target_dir=$(get_path "$agent")
    local target_file="${target_dir}/SKILL.md"

    echo -n "Installing to ${agent} (${target_dir})... "

    # Create directory if it doesn't exist
    if ! mkdir -p "$target_dir" 2>/dev/null; then
        echo -e "${RED}FAILED${NC} (cannot create directory)"
        return 1
    fi

    # Symlink (replaces stale rsync copies): edits to the repo source
    # propagate instantly instead of going stale silently.
    if ln -sfn "$SKILL_SOURCE" "$target_file" 2>/dev/null; then
        echo -e "${GREEN}OK${NC}"
        return 0
    else
        echo -e "${RED}FAILED${NC} (cannot create symlink)"
        return 1
    fi
}

uninstall_skill() {
    local agent="$1"
    local target_dir=$(get_path "$agent")
    local target_file="${target_dir}/SKILL.md"

    echo -n "Removing from ${agent} (${target_dir})... "

    if [[ -f "$target_file" ]]; then
        if rm "$target_file" 2>/dev/null; then
            echo -e "${GREEN}OK${NC}"
            # Try to remove empty parent directories
            rmdir "$target_dir" 2>/dev/null || true
            rmdir "$(dirname "$target_dir")" 2>/dev/null || true
            return 0
        else
            echo -e "${RED}FAILED${NC} (cannot remove file)"
            return 1
        fi
    else
        echo -e "${YELLOW}SKIPPED${NC} (not installed)"
        return 0
    fi
}

# Main logic
if $STATUS; then
    show_status
    exit 0
fi

if $UNINSTALL; then
    echo -e "${BLUE}Uninstalling skylark skill from all locations...${NC}"
    echo ""
    for agent in $(get_all_agents); do
        uninstall_skill "$agent"
    done
    echo ""
    echo -e "${GREEN}Uninstall complete.${NC}"
    exit 0
fi

# Determine which agents to install to
AGENTS_TO_INSTALL=()
if $INSTALL_ALL; then
    for agent in $(get_all_agents); do
        AGENTS_TO_INSTALL+=("$agent")
    done
else
    AGENTS_TO_INSTALL=("${INSTALL_TARGETS[@]}")
fi

echo -e "${BLUE}Installing skylark skill to ${#AGENTS_TO_INSTALL[@]} location(s)...${NC}"
echo ""

SUCCESS_COUNT=0
FAIL_COUNT=0

for agent in "${AGENTS_TO_INSTALL[@]}"; do
    if install_skill "$agent"; then
        ((++SUCCESS_COUNT))
    else
        ((++FAIL_COUNT))
    fi
done

echo ""
if [[ $FAIL_COUNT -eq 0 ]]; then
    echo -e "${GREEN}Installation complete. Installed to ${SUCCESS_COUNT} location(s).${NC}"
else
    echo -e "${YELLOW}Installation finished with ${FAIL_COUNT} failure(s) and ${SUCCESS_COUNT} success(es).${NC}"
fi

echo ""
echo -e "${BLUE}Next steps:${NC}"
echo "  1. Restart your agent (Codex, Claude, Pi, or OpenCode) to pick up the new skill"
echo "  2. The skylark skill should now be available in your agent's skill list"
echo "  3. Run: skylark --help to verify the CLI is working"
echo ""
echo -e "For more information, see: ${SKILL_SOURCE}"
