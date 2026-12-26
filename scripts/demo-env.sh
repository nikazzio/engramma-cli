# shellcheck shell=bash
# Prepare a throwaway home with fake data for the Engramma demo: an archive with
# one workspace, a project remote and an archive remote that rejects the first
# push. Source it, then run `eng app`. Nothing outside the temporary directory is
# touched. Used by scripts/demo.sh and scripts/demo.tape.

# CDPATH would make cd print the directory into the path.
DEMO_ROOT="$(CDPATH="" cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
DEMO_PROGRAM="${ENG_TEST_BINARY:-$DEMO_ROOT/bin/eng}"
if [[ -z "${ENG_TEST_BINARY:-}" && ! -x "$DEMO_PROGRAM" ]]; then
	DEMO_PROGRAM="$DEMO_ROOT/target/release/eng"
fi
if [[ ! -x "$DEMO_PROGRAM" ]]; then
	echo "Engramma executable missing: build with cargo build --locked --release" >&2
	return 1
fi
DEMO="$(mktemp -d)"
export DEMO

# Isolate every location Engramma and Git read or write.
export HOME="$DEMO/home" XDG_CONFIG_HOME="$DEMO/config"
export XDG_DATA_HOME="$DEMO/data" XDG_STATE_HOME="$DEMO/state"
export XDG_CACHE_HOME="$DEMO/cache"
export GIT_CONFIG_GLOBAL="$DEMO/gitconfig" GIT_CONFIG_NOSYSTEM=1
export ENGRAMMA_CLAUDE_HOME="$DEMO/claude" CODEX_HOME="$DEMO/codex"
export COPILOT_HOME="$DEMO/copilot" ENGRAMMA_NO_MISE=1
export ENGRAMMA_MISE="$DEMO/mise"
unset ENGRAMMA_DIR ENGRAMMA_DATA_DIR ENGRAMMA_UPDATED
export SHELL=/bin/bash PATH="$HOME/.local/bin:$PATH"
mkdir -p "$HOME/.local/bin"
# shellcheck disable=SC2016 # expanded by the fake mise
printf '#!/bin/sh\n[ "$1" = ls ] && echo "{}"\nexit 0\n' >"$ENGRAMMA_MISE"
chmod +x "$ENGRAMMA_MISE"
# shellcheck disable=SC2016 # written literally into the demo .bashrc
printf '%s\n' 'eval "$(mise activate bash)"' >"$HOME/.bashrc"
# The header shows the computer name: the demo uses a neutral one.
printf '#!/bin/sh\necho laptop\n' >"$HOME/.local/bin/hostname"
chmod +x "$HOME/.local/bin/hostname"
git config --file "$GIT_CONFIG_GLOBAL" user.name "Demo"
git config --file "$GIT_CONFIG_GLOBAL" user.email demo@example.com

eng() { "$DEMO_PROGRAM" "$@"; }

git init -q -b main "$DEMO/seed"
git -C "$DEMO/seed" commit -q --allow-empty -m "Demo project"
git clone -q --bare "$DEMO/seed" "$DEMO/catalog-api.git"
# The workspace lists a readable address; Git maps it to the local remote.
DEMO_PROJECT_URL=https://example.com/team/catalog-api.git
git config --file "$GIT_CONFIG_GLOBAL" url."$DEMO/catalog-api.git".insteadOf "$DEMO_PROJECT_URL"

eng init "$HOME/engramma-data" >/dev/null
eng setup "$HOME/engramma-data" --agents none --yes --non-interactive --plain >/dev/null
eng new studio >/dev/null
eng add studio "$DEMO_PROJECT_URL" >/dev/null
git -C "$HOME/engramma-data" add -A
git -C "$HOME/engramma-data" commit -qm "Demo workspace"
git clone -q --bare "$HOME/engramma-data" "$DEMO/remote.git"
git -C "$HOME/engramma-data" remote add origin "$DEMO/remote.git"
git -C "$HOME/engramma-data" push -qu origin HEAD
if [[ ! -d "$HOME/engramma-data/workspaces/studio" ]]; then
	echo "The demo could not prepare its archive in $DEMO" >&2
	return 1
fi

# The archive remote rejects the first push it receives, then accepts the rest.
cat >"$DEMO/remote.git/hooks/pre-receive" <<'HOOK'
#!/bin/sh
marker="$(dirname "$0")/rejected-once"
[ -e "$marker" ] && exit 0
touch "$marker"
echo "demo remote: push rejected once on purpose" >&2
exit 1
HOOK
chmod +x "$DEMO/remote.git/hooks/pre-receive"
CDPATH="" cd "$HOME" || return
