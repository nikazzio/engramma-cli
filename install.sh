#!/usr/bin/env bash
# Installs the latest published Engramma release for the current user:
#
#   curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash
#
# The package is verified against the SHA256SUMS of its release, unpacked in
# ${XDG_DATA_HOME:-~/.local/share}/engramma/program and then the guided setup
# starts. Later updates: eng update. Options: --no-setup skips the guided setup.
set -euo pipefail

REPO="nikazzio/engramma-cli"
RELEASES_API="${ENGRAMMA_RELEASES_API:-https://api.github.com/repos/$REPO/releases?per_page=100}"
DOWNLOADS="${ENGRAMMA_DOWNLOADS:-https://github.com/$REPO/releases/download}"
PROGRAM_DIR="${ENGRAMMA_PROGRAM_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/engramma/program}"
RUN_SETUP=true

fail() {
	printf 'engramma install: %s\n' "$1" >&2
	exit 1
}

for argument in "$@"; do
	case "$argument" in
		--no-setup) RUN_SETUP=false ;;
		*) fail "unknown option $argument (only --no-setup)" ;;
	esac
done

((BASH_VERSINFO[0] >= 5)) || fail "Bash 5 or later is required"
for command in curl tar python3 git sha256sum; do
	command -v "$command" >/dev/null || fail "$command is required: install it and run the installer again"
done

if [[ -e "$PROGRAM_DIR" ]]; then
	printf 'Engramma is already installed in %s.\nTo update it: eng update\n' "$PROGRAM_DIR"
	exit 0
fi

# The highest version among the published releases, betas included, as eng update does.
version="$(python3 - "$RELEASES_API" <<'PY'
import json, re, subprocess, sys
pattern = re.compile(r"(\d+)\.(\d+)\.(\d+)(?:-beta\.(\d+))?")
def key(version):
    major, minor, patch, beta = pattern.fullmatch(version).groups()
    return int(major), int(minor), int(patch), beta is None, int(beta or 0)
api = sys.argv[1]
separator = "&" if "?" in api else "?"
versions = []
page = 1
while True:
    url = api if page == 1 else f"{api}{separator}page={page}"
    releases = json.loads(subprocess.check_output(["curl", "-fsSL", "--max-time", "20", url]))
    for release in releases:
        version = release["tag_name"].removeprefix("v")
        if not release["draft"] and pattern.fullmatch(version):
            versions.append(version)
    if len(releases) < 100:
        break
    page += 1
print(max(versions, key=key) if versions else "")
PY
)" || fail "cannot read the list of releases"
[[ -n "$version" ]] || fail "no published release found"

parent="$(dirname "$PROGRAM_DIR")"
mkdir -p "$parent"
staging="$(mktemp -d "$parent/.engramma-install-XXXXXXXX")"
trap 'rm -rf -- "$staging"' EXIT

package="engramma-$version.tar.gz"
printf 'Downloading Engramma %s...\n' "$version"
curl -fsSL -o "$staging/$package" "$DOWNLOADS/v$version/$package" || fail "cannot download $package"
curl -fsSL -o "$staging/SHA256SUMS" "$DOWNLOADS/v$version/SHA256SUMS" || fail "cannot download the checksums of $version"
(cd "$staging" && grep -E "^[0-9a-f]{64}  $package\$" SHA256SUMS | sha256sum --check --status) ||
	fail "the checksum of $package does not match: nothing installed"

mkdir "$staging/unpacked"
tar -xzf "$staging/$package" -C "$staging/unpacked" --no-same-owner --no-same-permissions
[[ "$(ls -A "$staging/unpacked")" == "engramma-$version" ]] || fail "unexpected content in $package: nothing installed"
[[ "$(cat "$staging/unpacked/engramma-$version/VERSION")" == "$version" ]] || fail "unexpected version in $package: nothing installed"
mv -T -- "$staging/unpacked/engramma-$version" "$PROGRAM_DIR"
printf 'Engramma %s installed in %s.\n' "$version" "$PROGRAM_DIR"

# mise installs the programs of the archive and of each workspace: offered here,
# before the guided setup, when it is missing and a terminal can answer.
if ! command -v mise >/dev/null && [[ ! -x "$HOME/.local/bin/mise" ]]; then
	if $RUN_SETUP && { : <>/dev/tty; } 2>/dev/null; then
		printf 'mise is not installed: Engramma uses it for the programs of your workspaces.\n'
		printf 'Install it now with its official installer (curl https://mise.run | sh)? [Y/n] '
		read -r answer </dev/tty || answer=n
		if [[ -z "$answer" || "${answer,,}" == y || "${answer,,}" == yes ]]; then
			curl -fsSL https://mise.run | sh || printf 'mise was not installed: eng setup offers it again.\n'
		fi
	else
		printf 'mise is not installed. Install it with: curl https://mise.run | sh\n'
	fi
fi

if $RUN_SETUP && { : <>/dev/tty; } 2>/dev/null; then
	exec "$PROGRAM_DIR/bin/sync.sh" setup --wizard </dev/tty
fi
printf 'Next step, in a terminal: %s setup --wizard\n' "$PROGRAM_DIR/bin/sync.sh"
