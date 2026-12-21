#!/usr/bin/env bats

load helpers

INSTALLER="$BATS_TEST_DIRNAME/../install.sh"

setup() {
	TEST_ROOT="$(mktemp -d)"
	export HOME="$TEST_ROOT/home" XDG_DATA_HOME="$TEST_ROOT/home/.local/share"
	mkdir -p "$HOME" "$TEST_ROOT/releases"
	export ENGRAMMA_RELEASES_API="file://$TEST_ROOT/releases.json"
	export ENGRAMMA_DOWNLOADS="file://$TEST_ROOT/releases"
	PROGRAM="$XDG_DATA_HOME/engramma/program"
	TARGET="$(uname -m)-unknown-linux-musl"
}

teardown() {
	rm -rf "$TEST_ROOT"
}

# A published release: its package, as scripts/package.py builds it, and SHA256SUMS.
publish() {
	local version="$1" stem="engramma-$1-$TARGET" release="$TEST_ROOT/releases/v$1"
	local source="$TEST_ROOT/build/$stem"
	mkdir -p "$source/bin" "$release"
	echo "$version" >"$source/VERSION"
	printf '#!/bin/sh\necho "setup $*"\n' >"$source/bin/eng"
	chmod +x "$source/bin/eng"
	tar -czf "$release/$stem.tar.gz" -C "$TEST_ROOT/build" "$stem/VERSION" "$stem/bin/eng"
	(cd "$release" && sha256sum "$stem.tar.gz" >SHA256SUMS)
}

releases() {
	"$PYTHON" -c 'import json, sys; print(json.dumps([{"tag_name": t, "draft": t.endswith("+draft")} for t in sys.argv[1:]]))' "$@" >"$TEST_ROOT/releases.json"
}

@test "installs the highest published release, betas included, verified" {
	publish 0.1.0-beta.3
	publish 0.1.0-beta.4
	releases v0.1.0-beta.3 v0.1.0-beta.4 v0.2.0+draft
	run bash "$INSTALLER" --no-setup
	[ "$status" -eq 0 ]
	[[ "$output" == *"Engramma 0.1.0-beta.4 installed in $PROGRAM"* ]]
	[[ "$output" == *"Next step, in a terminal: $PROGRAM/bin/eng setup --wizard"* ]]
	[ "$(cat "$PROGRAM/VERSION")" = 0.1.0-beta.4 ]
	[ -x "$PROGRAM/bin/eng" ]
	[ -z "$(find "$XDG_DATA_HOME/engramma" -maxdepth 1 -name '.engramma-install-*')" ]
}

@test "the installer compares published releases across pages" {
	mkdir -p "$TEST_ROOT/bin"
	releases v0.1.0-beta.{1..100}
	publish 0.1.0-beta.101
	export TEST_ROOT
	export REAL_CURL
	REAL_CURL="$(command -v curl)"
	cat >"$TEST_ROOT/bin/curl" <<'EOF'
#!/bin/bash
case "$*" in
	*'?per_page=100') cat "$TEST_ROOT/releases.json" ;;
	*'?per_page=100&page=2') echo '[{"tag_name":"v0.1.0-beta.101","draft":false},{"tag_name":"v0.1.0","draft":true}]' ;;
	*) exec "$REAL_CURL" "$@" ;;
esac
EOF
	chmod +x "$TEST_ROOT/bin/curl"
	PATH="$TEST_ROOT/bin:$PATH" ENGRAMMA_RELEASES_API="https://example.invalid/releases?per_page=100" run bash "$INSTALLER" --no-setup
	[ "$status" -eq 0 ]
	[ "$(cat "$PROGRAM/VERSION")" = 0.1.0-beta.101 ]
}

@test "a stable release wins over the betas of the same version" {
	publish 0.1.0
	publish 0.1.0-beta.9
	releases v0.1.0-beta.9 v0.1.0
	run bash "$INSTALLER" --no-setup
	[ "$(cat "$PROGRAM/VERSION")" = 0.1.0 ]
}

@test "a package that does not match its checksum installs nothing" {
	publish 0.1.0
	releases v0.1.0
	echo tampered >>"$TEST_ROOT/releases/v0.1.0/engramma-0.1.0-$TARGET.tar.gz"
	run bash "$INSTALLER" --no-setup
	[ "$status" -eq 1 ]
	[[ "$output" == *"checksum of engramma-0.1.0-$TARGET.tar.gz does not match: nothing installed"* ]]
	[ ! -e "$PROGRAM" ]
	[ -z "$(find "$XDG_DATA_HOME/engramma" -mindepth 1 -maxdepth 1)" ]
}

@test "an existing installation is left as it is" {
	publish 0.1.0
	releases v0.1.0
	mkdir -p "$PROGRAM"
	echo 0.0.9 >"$PROGRAM/VERSION"
	run bash "$INSTALLER" --no-setup
	[ "$status" -eq 0 ]
	[[ "$output" == *"already installed in $PROGRAM"*"eng update"* ]]
	[ "$(cat "$PROGRAM/VERSION")" = 0.0.9 ]
}

@test "without published releases or with an unknown option nothing is installed" {
	releases
	run bash "$INSTALLER" --no-setup
	[ "$status" -eq 1 ]
	[[ "$output" == *"no published release found"* ]]
	run bash "$INSTALLER" --force
	[ "$status" -eq 1 ]
	[[ "$output" == *"unknown option --force"* ]]
	[ ! -e "$PROGRAM" ]
}

bash_installation() {
	mkdir -p "$PROGRAM/bin" "$HOME/.local/bin"
	echo 0.1.0-beta.6 >"$PROGRAM/VERSION"
	printf '#!/bin/sh\necho "Engramma 0.1.0-beta.6"\n' >"$PROGRAM/bin/sync.sh"
	chmod +x "$PROGRAM/bin/sync.sh"
	ln -s "$PROGRAM/bin/sync.sh" "$HOME/.local/bin/eng"
	ln -s "$PROGRAM/bin/sync.sh" "$HOME/.local/bin/engramma"
	publish 0.1.0-beta.7
	releases v0.1.0-beta.7
	local stem="engramma-0.1.0-beta.7-$TARGET"
	cat >"$TEST_ROOT/build/$stem/bin/eng" <<'EOF'
#!/bin/sh
if [ "$FAIL_ALIAS" = "$0" ]; then exit 1; fi
echo "Engramma 0.1.0-beta.7"
EOF
	(cd "$TEST_ROOT/releases/v0.1.0-beta.7" && tar czf "$stem.tar.gz" -C "$TEST_ROOT/build" "$stem/VERSION" "$stem/bin/eng" && sha256sum "$stem.tar.gz" >SHA256SUMS)
}

@test "Bash migration switches both commands and restores the original offline" {
	bash_installation
	bash "$INSTALLER" --migrate-bash
	[ "$("$HOME/.local/bin/eng" --version)" = "Engramma 0.1.0-beta.7" ]
	[ "$("$HOME/.local/bin/engramma" --version)" = "Engramma 0.1.0-beta.7" ]
	[ -x "$PROGRAM-bash-backup/bin/sync.sh" ]
	ENGRAMMA_RELEASES_API=file:///unavailable bash "$INSTALLER" --restore-bash
	[ "$("$HOME/.local/bin/eng" --version)" = "Engramma 0.1.0-beta.6" ]
	[ "$(readlink "$HOME/.local/bin/engramma")" = "$PROGRAM/bin/sync.sh" ]
}

@test "Bash migration rolls back a failed alias and preserves an existing backup" {
	bash_installation
	FAIL_ALIAS="$HOME/.local/bin/engramma" run bash "$INSTALLER" --migrate-bash
	[ "$status" -ne 0 ]
	[ -x "$PROGRAM/bin/sync.sh" ]
	[ "$(readlink "$HOME/.local/bin/eng")" = "$PROGRAM/bin/sync.sh" ]
	[ "$(readlink "$HOME/.local/bin/engramma")" = "$PROGRAM/bin/sync.sh" ]
	mkdir "$PROGRAM-bash-backup"
	echo original >"$PROGRAM-bash-backup/keep"
	run bash "$INSTALLER" --migrate-bash
	[ "$status" -ne 0 ]
	[ "$(cat "$PROGRAM-bash-backup/keep")" = original ]
}
