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
ACTION=install

fail() {
	printf 'engramma install: %s\n' "$1" >&2
	exit 1
}

# Keep this transaction in the installer so rollback works offline, even if
# the newly installed executable cannot start.
switch_program() {
	python3 - "$PROGRAM_DIR" "$ACTION" "$1" <<'PYTHON'
import ctypes
import fcntl
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile

root, action, package = sys.argv[1:]
active = Path(root).absolute()
backup = active.with_name(active.name + "-bash-backup")
restoring = action == "restore"
commands = [Path.home() / ".local/bin" / name for name in ("eng", "engramma")]
bash, rust = "bin/sync.sh", "bin/eng"
old, new = (rust, bash) if restoring else (bash, rust)
rename = ctypes.CDLL(None, use_errno=True).renameat2
NOREPLACE, EXCHANGE = 1, 2


def move(source, target, flags):
    if rename(-100, os.fsencode(source), -100, os.fsencode(target), flags):
        raise OSError(ctypes.get_errno(), os.strerror(ctypes.get_errno()), str(target))


def version(directory, executable):
    if directory.is_symlink() or not directory.is_dir() or (directory / ".git").exists():
        raise ValueError(f"Expected an installed release in {directory}")
    binary = directory / executable
    if not binary.is_file() or binary.is_symlink() or not os.access(binary, os.X_OK):
        raise ValueError(f"Missing executable: {binary}")
    value = (directory / "VERSION").read_text().strip()
    if not re.fullmatch(r"\d+\.\d+\.\d+(?:-beta\.\d+)?", value):
        raise ValueError(f"Invalid VERSION in {directory}")
    return value


def verify(binary, expected):
    result = subprocess.check_output([binary, "--version"], text=True, timeout=10)
    if result.strip() != f"Engramma {expected}":
        raise ValueError(f"Unexpected version from {binary}")


def switch():
    lock = os.open(active.parent, os.O_DIRECTORY)
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    current = version(active, old)
    candidate = backup if restoring else Path(package)
    expected = version(candidate, new)
    verify(candidate / new, expected)
    remaining = []
    for link in commands:
        if restoring and link.is_symlink() and link.readlink() == active / new:
            continue
        if not link.is_symlink() or link.readlink() != active / old:
            raise ValueError(f"Expected {link} to point to {active / old}. Nothing changed.")
        remaining.append(link)
    # Prepare links on their own filesystem. Do not follow a link to a
    # different installation or replace a file created during the switch.
    tmp = Path(tempfile.mkdtemp(dir=commands[0].parent, prefix=".engramma-"))
    try:
        pending = []
        for link in remaining:
            staged = tmp / link.name
            staged.symlink_to(active / new)
            pending.append((link, staged))
        signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGHUP, signal.SIGINT, signal.SIGTERM})
        if not restoring:
            move(candidate, backup, NOREPLACE)
        changed = []
        try:
            for live, alternate in [(active, backup), *pending]:
                move(live, alternate, EXCHANGE)
                changed.append((live, alternate))
                if live != active and alternate.readlink() != active / old:
                    raise ValueError(f"{live} changed during migration")
            for link in commands:
                verify(link, expected)
        except BaseException:
            for live, alternate in reversed(changed):
                move(live, alternate, EXCHANGE)
            if not restoring:
                move(backup, candidate, NOREPLACE)
            raise
    finally:
        # Keep unexpected files for recovery even if rollback itself failed.
        for _, staged in pending:
            if staged.is_symlink() and staged.readlink() in (active / old, active / new):
                staged.unlink()
        if not any(tmp.iterdir()):
            tmp.rmdir()
    saved = backup
    if restoring:
        saved = Path(tempfile.mkdtemp(dir=active.parent, prefix=f"engramma-rust-{current}-")) / "program"
        move(backup, saved, NOREPLACE)
    print(f"Engramma {expected} active. Previous installation saved in {saved}.")


try:
    switch()
except (OSError, ValueError, subprocess.SubprocessError) as error:
    sys.exit(f"engramma install: {error}")
PYTHON
}

for argument in "$@"; do
	case "$argument" in
		--no-setup) RUN_SETUP=false ;;
		--migrate-bash | --restore-bash)
			[[ "$ACTION" == install ]] || fail "choose only one migration action"
			ACTION="${argument%-bash}"
			ACTION="${ACTION#--}"
			;;
		*) fail "unknown option $argument (use --no-setup, --migrate-bash or --restore-bash)" ;;
	esac
done

((BASH_VERSINFO[0] >= 5)) || fail "Bash 5 or later is required"
if [[ "$ACTION" == restore ]]; then
	switch_program ""
	exit 0
fi
for command in curl python3 git sha256sum; do
	command -v "$command" >/dev/null || fail "$command is required: install it and run the installer again"
done

if [[ "$ACTION" == migrate ]]; then
	[[ -x "$PROGRAM_DIR/bin/sync.sh" && ! -e "$PROGRAM_DIR/bin/eng" ]] || fail "expected an installed Bash release"
	[[ ! -e "$PROGRAM_DIR-bash-backup" && ! -L "$PROGRAM_DIR-bash-backup" ]] || fail "Bash backup already exists"
elif [[ -e "$PROGRAM_DIR" || -L "$PROGRAM_DIR" ]]; then
	if [[ -x "$PROGRAM_DIR/bin/sync.sh" && ! -e "$PROGRAM_DIR/bin/eng" ]]; then
		printf 'Bash installation found. Run this installer with --migrate-bash to switch to Rust.\n'
		exit 0
	fi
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

case "$(uname -sm)" in
	"Linux x86_64") target=x86_64-unknown-linux-musl ;;
	"Linux aarch64") target=aarch64-unknown-linux-musl ;;
	*) fail "this platform is not supported" ;;
esac
stem="engramma-$version-$target"
package="$stem.tar.gz"
printf 'Downloading Engramma %s...\n' "$version"
curl -fsSL -o "$staging/$package" "$DOWNLOADS/v$version/$package" || fail "cannot download $package"
curl -fsSL -o "$staging/SHA256SUMS" "$DOWNLOADS/v$version/SHA256SUMS" || fail "cannot download the checksums of $version"
if ! awk -v name="$package" 'length($1) == 64 && $1 ~ /^[a-f0-9]+$/ && $0 == $1 "  " name {print; count++} END {exit(count != 1)}' \
	"$staging/SHA256SUMS" >"$staging/checksum" ||
	! (cd "$staging" && sha256sum --check --status checksum); then
	fail "the checksum of $package does not match: nothing installed"
fi

mkdir "$staging/unpacked"
if ! python3 - "$staging/$package" "$staging/unpacked/$stem" "$stem" <<'PYTHON'
import os
from pathlib import Path, PurePosixPath
import shutil
import sys
import tarfile

archive, raw_output, expected = sys.argv[1:]
output = Path(raw_output)
with tarfile.open(archive, "r:gz") as payload:
    for member in payload:
        parts = PurePosixPath(member.name).parts
        if not member.isfile() or parts[:1] != (expected,) or len(parts) < 2 or {"..", ".git"}.intersection(parts):
            sys.exit(1)
        file = output.joinpath(*parts[1:])
        file.parent.mkdir(parents=True, exist_ok=True)
        with file.open("xb") as target, payload.extractfile(member) as source:
            shutil.copyfileobj(source, target)
        os.chmod(file, 0o755 if member.mode & 0o111 else 0o644)
PYTHON
then
	fail "unexpected content in $package: nothing installed"
fi
[[ "$(cat "$staging/unpacked/$stem/VERSION")" == "$version" ]] || fail "unexpected version in $package: nothing installed"
[[ -x "$staging/unpacked/$stem/bin/eng" ]] || fail "executable missing from $package: nothing installed"
if [[ "$ACTION" == migrate ]]; then
	switch_program "$staging/unpacked/$stem"
	exit 0
fi
mv -Tn -- "$staging/unpacked/$stem" "$PROGRAM_DIR"
[[ ! -e "$staging/unpacked/$stem" ]] || fail "the installation directory appeared while downloading: nothing replaced"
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
	exec "$PROGRAM_DIR/bin/eng" setup --wizard </dev/tty
fi
printf 'Next step, in a terminal: %s setup --wizard\n' "$PROGRAM_DIR/bin/eng"
