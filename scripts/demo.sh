#!/usr/bin/env bash
# Run a complete Engramma sync in a throwaway home with fake data and two
# local Git remotes. Nothing outside the temporary directory is touched.
set -euo pipefail

eng="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)/bin/sync.sh"
demo="$(mktemp -d)"

# Isolate every location Engramma and Git read or write.
export HOME="$demo/home" XDG_CONFIG_HOME="$demo/config"
export XDG_DATA_HOME="$demo/data" XDG_STATE_HOME="$demo/state"
export XDG_CACHE_HOME="$demo/cache"
export GIT_CONFIG_GLOBAL="$demo/gitconfig" GIT_CONFIG_NOSYSTEM=1
export ENGRAMMA_CLAUDE_HOME="$demo/claude" CODEX_HOME="$demo/codex"
export COPILOT_HOME="$demo/copilot" ENGRAMMA_NO_MISE=1
unset ENGRAMMA_DIR ENGRAMMA_DATA_DIR ENGRAMMA_UPDATED
export SHELL=/bin/bash PATH="$HOME/.local/bin:$PATH"
mkdir -p "$HOME"
# shellcheck disable=SC2016 # written literally into the demo .bashrc
printf '%s\n' 'eval "$(mise activate bash)"' >"$HOME/.bashrc"
git config --file "$GIT_CONFIG_GLOBAL" user.name "Demo"
git config --file "$GIT_CONFIG_GLOBAL" user.email demo@example.com

step() { printf '\n== %s\n' "$1"; }

step "Create a project remote and an archive with one workspace"
git init -q -b main "$demo/seed"
git -C "$demo/seed" commit -q --allow-empty -m "Demo project"
git clone -q --bare "$demo/seed" "$demo/app.git"
"$eng" init "$demo/archive"
"$eng" setup "$demo/archive" --agents none --non-interactive --plain
"$eng" new studio
"$eng" add studio "$demo/app.git"
git -C "$demo/archive" add -A
git -C "$demo/archive" commit -qm "Demo workspace"
git clone -q --bare "$demo/archive" "$demo/remote.git"
git -C "$demo/archive" remote add origin "$demo/remote.git"
git -C "$demo/archive" push -qu origin HEAD

step "Preview, then sync and check the workspace"
"$eng" sync studio --dry-run --plain
test ! -e "$HOME/workspace/studio"
"$eng" sync studio --non-interactive --plain
"$eng" check studio --plain
test -d "$HOME/workspace/studio/app/.git"

step "Save a note while the remote rejects pushes, then retry"
printf 'Demo note\n' >"$demo/archive/workspaces/studio/demo.md"
reject="$demo/remote.git/hooks/pre-receive"
printf '#!/bin/sh\nexit 1\n' >"$reject"
chmod +x "$reject"
if "$eng" save studio; then exit 1; fi
test "$(git -C "$demo/archive" rev-list --count '@{upstream}..HEAD')" = 1
printf '#!/bin/sh\nexit 0\n' >"$reject"
"$eng" save studio

step "The note is on the remote"
git --git-dir="$demo/remote.git" show HEAD:workspaces/studio/demo.md
