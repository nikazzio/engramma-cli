#!/usr/bin/env bash
# Run a complete Engramma sync in a throwaway home with fake data and two
# local Git remotes. Nothing outside the temporary directory is touched.
set -euo pipefail

step() { printf '\n== %s\n' "$1"; }

step "Create a project remote and an archive with one workspace"
# shellcheck source=scripts/demo-env.sh
source "$(dirname -- "${BASH_SOURCE[0]}")/demo-env.sh"
echo "Demo directory: $DEMO"

step "Preview, then sync and check the workspace"
eng sync studio --dry-run --plain
test ! -e "$HOME/workspace/studio"
eng sync studio --non-interactive --plain
eng check studio --plain
test -d "$HOME/workspace/studio/catalog-api/.git"

step "Save a note while the remote rejects pushes, then retry"
printf 'Demo note\n' >"$HOME/engramma-data/workspaces/studio/demo.md"
if eng save studio; then exit 1; fi
test "$(git -C "$HOME/engramma-data" rev-list --count '@{upstream}..HEAD')" = 1
eng save studio

step "The note is on the remote"
git --git-dir="$DEMO/remote.git" show HEAD:workspaces/studio/demo.md
