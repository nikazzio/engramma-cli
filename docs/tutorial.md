# Run the demo

Follow a complete sync on your own computer. The commands run in a Bash subshell with a temporary home directory, fake data, and two local Git remotes. You need Linux or WSL, Git, and mise.

## Preview, sync, and retry a push

From the Engramma source directory, run the following block. The demo creates its own Git identity and points both remotes at local directories.

<!-- demo-start -->
```bash
(
  set -e
  eng="$(pwd)/bin/sync.sh"
  demo="$(mktemp -d)"
  export HOME="$demo/home" XDG_CONFIG_HOME="$demo/config"
  export XDG_DATA_HOME="$demo/data" XDG_STATE_HOME="$demo/state"
  export XDG_CACHE_HOME="$demo/cache"
  export GIT_CONFIG_GLOBAL="$demo/gitconfig" GIT_CONFIG_NOSYSTEM=1
  export ENGRAMMA_CLAUDE_HOME="$demo/claude" CODEX_HOME="$demo/codex"
  export COPILOT_HOME="$demo/copilot" ENGRAMMA_NO_MISE=1
  unset ENGRAMMA_DIR ENGRAMMA_DATA_DIR ENGRAMMA_UPDATED
  export SHELL=/bin/bash PATH="$HOME/.local/bin:$PATH"
  mkdir -p "$HOME"
  printf '%s\n' 'eval "$(mise activate bash)"' >"$HOME/.bashrc"
  git config --file "$GIT_CONFIG_GLOBAL" user.name "Demo"
  git config --file "$GIT_CONFIG_GLOBAL" user.email demo@example.com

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

  "$eng" sync studio --dry-run --plain
  test ! -e "$HOME/workspace/studio"
  "$eng" sync studio --non-interactive --plain
  "$eng" check studio --plain
  test -d "$HOME/workspace/studio/app/.git"

  printf 'Demo note\n' >"$demo/archive/workspaces/studio/demo.md"
  reject="$demo/remote.git/hooks/pre-receive"
  printf '#!/bin/sh\nexit 1\n' >"$reject"
  chmod +x "$reject"
  if "$eng" save studio; then exit 1; fi
  test "$(git -C "$demo/archive" rev-list --count '@{upstream}..HEAD')" = 1
  printf '#!/bin/sh\nexit 0\n' >"$reject"
  "$eng" save studio
  git --git-dir="$demo/remote.git" show HEAD:workspaces/studio/demo.md
)
```
<!-- demo-end -->

The preview leaves the projects directory empty. Sync creates the checkout and check verifies it. The first save creates a commit and the demo remote rejects its push. The second save retries that same commit. The final line, `Demo note`, comes from the remote.

The path printed by `init` identifies the temporary demo directory if you want to inspect it. The CLI output is in Italian. For instance, `push fallito` is a failed push and `push fatto` confirms the retry.

Use [Quickstart](getting-started.md) to connect your own private archive, or read [Sync across computers](multi-computer.md) for the save and retry workflow.
