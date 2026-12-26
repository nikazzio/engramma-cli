#!/usr/bin/env bash
# Verify a native release package through the installer on an isolated computer.
set -euo pipefail

root="$(CDPATH="" cd -- "$(dirname -- "$0")/.." && pwd)"
target="${1:-$(uname -m)-unknown-linux-musl}"
version="$(cat "$root/VERSION")"
asset="engramma-$version-$target.tar.gz"
staging="$(mktemp -d)"
trap 'rm -rf -- "$staging"' EXIT

mkdir -p "$staging/releases/v$version" "$staging/home" "$staging/bin"
printf '[{"tag_name":"v%s","draft":false}]\n' "$version" >"$staging/releases.json"
cp -- "$root/dist/$asset" "$root/dist/SHA256SUMS" "$staging/releases/v$version/"
# shellcheck disable=SC2016 # expanded by the fake mise
printf '#!/bin/sh\n[ "$1" = ls ] && echo "{}"\nexit 0\n' >"$staging/bin/mise"
chmod +x "$staging/bin/mise"
# shellcheck disable=SC2016 # Write the activation for the isolated interactive shell.
printf 'eval "$(mise activate bash)"\n' >"$staging/home/.bashrc"
cat >"$staging/gitconfig" <<'GIT'
[user]
	name = Test
	email = test@example.com
GIT

program="$staging/data/engramma/program"
binary="$program/bin/eng"
isolated=(
	env -i "PATH=$staging/bin:/usr/bin:/bin" "HOME=$staging/home" "SHELL=/bin/bash"
	"XDG_CONFIG_HOME=$staging/config" "XDG_DATA_HOME=$staging/data"
	"XDG_STATE_HOME=$staging/state" "XDG_CACHE_HOME=$staging/cache"
	"ENGRAMMA_CLAUDE_HOME=$staging/home/.claude" "CODEX_HOME=$staging/home/.codex"
	"COPILOT_HOME=$staging/home/.copilot" "ENGRAMMA_NO_MISE=1"
	"GIT_CONFIG_GLOBAL=$staging/gitconfig" GIT_CONFIG_NOSYSTEM=1
	"ENGRAMMA_RELEASES_API=file://$staging/releases.json"
	"ENGRAMMA_DOWNLOADS=file://$staging/releases"
)
"${isolated[@]}" bash "$root/install.sh" --no-setup
test "$("${isolated[@]}" "$binary" --version)" = "Engramma $version"
readelf -l "$binary" >"$staging/program-headers"
if grep -q INTERP "$staging/program-headers"; then exit 1; fi

"${isolated[@]}" "$binary" init "$staging/archive"
"${isolated[@]}" "$binary" setup --agents none --yes --non-interactive --plain
test "$(readlink "$staging/home/.local/bin/eng")" = "$binary"
test "$(readlink "$staging/home/.local/bin/engramma")" = "$binary"

# Exercise the installed executable with a local repository and no network access.
"${isolated[@]}" git init -q --bare "$staging/remote.git"
"${isolated[@]}" git -C "$staging/archive" remote add origin "$staging/remote.git"
"${isolated[@]}" git -C "$staging/archive" push -qu origin HEAD
seed="$staging/seed"
"${isolated[@]}" git init -q -b main "$seed"
echo sample >"$seed/README.md"
"${isolated[@]}" git -C "$seed" add README.md
"${isolated[@]}" git -C "$seed" commit -qm "test: seed compatibility workspace"
mkdir -p "$staging/archive/workspaces/demo"
printf '[repos]\nsample = { url = "%s", branch = "main" }\n' "$seed" >"$staging/archive/workspaces/demo/workspace.toml"
"${isolated[@]}" "$binary" sync demo --yes --non-interactive --plain
cmp "$seed/README.md" "$staging/home/workspace/demo/sample/README.md"
