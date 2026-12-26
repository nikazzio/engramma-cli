#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	unset ENGRAMMA_DIR
	ARCHIVE_CONFIG="$XDG_CONFIG_HOME/engramma/archive"
	# A valid archive to connect: a Git repo with workspaces/.
	SOURCE="$TEST_ROOT/source archive"
	mkdir -p "$SOURCE/workspaces/demo"
	echo 'format = 1' >"$SOURCE/engramma.toml"
	echo '[repos]' >"$SOURCE/workspaces/demo/workspace.toml"
	git -C "$SOURCE" init --quiet
	git -C "$SOURCE" add -A
	git -C "$SOURCE" commit --quiet -m "fixture"
}

teardown() {
	teardown_sandbox
}

@test "init creates an archive from the example with a first commit and remembers it" {
	run "$SYNC" init "$HOME/data"
	[ "$status" -eq 0 ]
	[ -d "$HOME/data/workspaces/demo" ]
	[ -f "$HOME/data/engramma.toml" ]
	[ "$(git -C "$HOME/data" log --format=%s)" = "initial archive" ]
	[ "$(git -C "$HOME/data" rev-parse --abbrev-ref HEAD)" = "main" ]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$HOME/data" ]
	[[ "$output" == *"remote add origin"* ]]
	[[ "$(ls -A "$HOME")" != *".engramma-init-"* ]]
}

@test "attaching an archive forwards the session choice and color to setup" {
	run "$SYNC" setup "$SOURCE" --agents claude --session-start check --color always -n
	[[ "$output" == *$'\e['*"would set session_start = check"* ]]
	[ ! -e "$ARCHIVE_CONFIG" ]
	mkdir -p "$HOME/.local/bin"
	ln -s /bin/true "$HOME/.local/bin/claude"
	run "$SYNC" setup --yes "file://$SOURCE" "$HOME/data" --agents claude --session-start check
	[ "$status" -eq 0 ]
	[ "$("$SYNC" config get session_start)" = check ]
	grep -q 'engramma session-start' "$ENGRAMMA_CLAUDE_HOME/settings.json"
}

@test "init without a folder uses the default one" {
	run "$SYNC" init
	[ "$status" -eq 0 ]
	[ -d "$HOME/engramma-data/.git" ]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$HOME/engramma-data" ]
}

@test "init refuses a folder that is not empty and leaves it as it was" {
	mkdir -p "$HOME/data"
	echo keep >"$HOME/data/mine.txt"
	run "$SYNC" init "$HOME/data"
	[ "$status" -eq 1 ]
	[[ "$output" == *"is not empty"* ]]
	[ "$(ls -A "$HOME/data")" = "mine.txt" ]
	[ ! -e "$ARCHIVE_CONFIG" ]
}

@test "init accepts an empty folder" {
	mkdir -p "$HOME/data"
	run "$SYNC" init "$HOME/data"
	[ "$status" -eq 0 ]
	[ -d "$HOME/data/.git" ]
}

@test "init keeps another saved archive and creates nothing" {
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	printf '%s\n' "$SOURCE" >"$ARCHIVE_CONFIG"
	run "$SYNC" init "$HOME/data"
	[ "$status" -eq 1 ]
	[[ "$output" == *"another archive is already saved"* ]]
	[ ! -e "$HOME/data" ]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$SOURCE" ]
}

@test "init dry run creates and saves nothing" {
	run "$SYNC" init "$HOME/data" -n
	[ "$status" -eq 0 ]
	[[ "$output" == *"would create"* ]]
	[ ! -e "$HOME/data" ]
	[ ! -e "$ARCHIVE_CONFIG" ]
}

@test "a failed first commit leaves no archive, no leftovers and no saved path" {
	: >"$TEST_ROOT/empty-gitconfig"
	run env GIT_CONFIG_GLOBAL="$TEST_ROOT/empty-gitconfig" GIT_CONFIG_COUNT=1 \
		GIT_CONFIG_KEY_0=user.useConfigOnly GIT_CONFIG_VALUE_0=true "$SYNC" init "$HOME/data"
	[ "$status" -eq 1 ]
	[[ "$output" == *"first commit failed"* ]]
	[ ! -e "$HOME/data" ]
	[ ! -e "$ARCHIVE_CONFIG" ]
	[[ "$(ls -A "$HOME")" != *".engramma-init-"* ]]
}

@test "init is not a name a workspace can take" {
	git -C "$SOURCE" config user.name Test
	run "$SYNC" --data-dir "$SOURCE" new init
	[ "$status" -eq 2 ]
	[[ "$output" == *"reserved for eng commands"* ]]
}

@test "setup with an archive folder remembers it and runs the setup" {
	run "$SYNC" setup --yes "$SOURCE"
	[ "$status" -eq 0 ]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$SOURCE" ]
	[ "$(readlink "$HOME/.local/bin/eng")" = "$(realpath "$SYNC")" ]
}

@test "setup dry run with an archive folder saves nothing" {
	run "$SYNC" setup "$SOURCE" -n
	[ "$status" -eq 0 ]
	[[ "$output" == *"would save"* ]]
	[ ! -e "$ARCHIVE_CONFIG" ]
	[ ! -e "$HOME/.local/bin/eng" ]
}

@test "setup with a folder that is not an archive saves nothing" {
	mkdir -p "$TEST_ROOT/plain"
	run "$SYNC" setup --yes "$TEST_ROOT/plain"
	[ "$status" -eq 1 ]
	[[ "$output" == *"Invalid archive"* ]]
	[ ! -e "$ARCHIVE_CONFIG" ]
}

@test "setup keeps a different saved archive" {
	mkdir -p "$XDG_CONFIG_HOME/engramma" "$TEST_ROOT/other/workspaces"
	git -C "$TEST_ROOT/other" init --quiet
	printf '%s\n' "$TEST_ROOT/other" >"$ARCHIVE_CONFIG"
	run "$SYNC" setup --yes "$SOURCE"
	[ "$status" -eq 1 ]
	[[ "$output" == *"another archive is already saved"* ]]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$TEST_ROOT/other" ]
}

@test "setup with a Git address clones the archive and remembers it" {
	run "$SYNC" setup --yes "file://$SOURCE" "$HOME/data"
	[ "$status" -eq 0 ]
	[ -d "$HOME/data/workspaces/demo" ]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$HOME/data" ]
}

@test "setup with an address that is not an archive removes the clone" {
	mkdir -p "$TEST_ROOT/not-archive"
	git -C "$TEST_ROOT/not-archive" init --quiet
	echo x >"$TEST_ROOT/not-archive/file"
	git -C "$TEST_ROOT/not-archive" add -A
	git -C "$TEST_ROOT/not-archive" commit --quiet -m x
	run "$SYNC" setup --yes "file://$TEST_ROOT/not-archive" "$HOME/data"
	[ "$status" -eq 1 ]
	[[ "$output" == *"is not an Engramma archive"* ]]
	[ ! -e "$HOME/data" ]
	[ ! -e "$ARCHIVE_CONFIG" ]
	[[ "$(ls -A "$HOME")" != *".engramma-clone-"* ]]
}

@test "setup with an address refuses a folder that is not empty" {
	mkdir -p "$HOME/data"
	echo keep >"$HOME/data/mine.txt"
	run "$SYNC" setup --yes "file://$SOURCE" "$HOME/data"
	[ "$status" -eq 1 ]
	[ "$(ls -A "$HOME/data")" = "mine.txt" ]
	[ ! -e "$ARCHIVE_CONFIG" ]
}

@test "setup with something that is neither a folder nor an address fails" {
	run "$SYNC" setup --yes "does-not-exist"
	[ "$status" -eq 1 ]
	[[ "$output" == *"neither a directory nor a Git address"* ]]
	[ ! -e "$ARCHIVE_CONFIG" ]
}

@test "help is available without archive and invalid arguments cannot install anything" {
	run "$SYNC" sync --yes --help
	[ "$status" -eq 0 ]
	[[ "$output" == *"Usage: eng sync"*"eng sync demo --dry-run"* ]]
	run bash -c '"$1" setup --bad-option >"$2" 2>"$3"' _ "$SYNC" "$TEST_ROOT/out" "$TEST_ROOT/err"
	[ "$status" -eq 2 ]
	[ ! -s "$TEST_ROOT/out" ]
	grep -qF 'Unknown option: --bad-option' "$TEST_ROOT/err"
	[ ! -e "$HOME/.local/bin/eng" ]
	[ ! -e "$ARCHIVE_CONFIG" ]
	run "$SYNC" integrations unexpected
	[ "$status" -eq 2 ]
}

@test "init prints a usable path to setup even when eng is absent and paths contain spaces" {
	run "$SYNC" init "$HOME/data with spaces"
	[ "$status" -eq 0 ]
	[[ "$output" == *'~/data\ with\ spaces remote add origin git@github.com:ACCOUNT/PRIVATE-ARCHIVE.git'* ]]
	[[ "$output" == *"finally: $(realpath "$SYNC") setup"* ]]
	[ ! -e "$HOME/.local/bin/eng" ]
}

@test "detach all forgets its saved archive only after success" {
	"$SYNC" setup --yes "$SOURCE"
	run "$SYNC" detach all --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"would forget the archive"* ]]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$SOURCE" ]
	run "$SYNC" detach --yes all
	[ "$status" -eq 0 ]
	[ ! -e "$ARCHIVE_CONFIG" ]
	[ -d "$SOURCE/.git" ]
	run "$SYNC" --print-data-dir
	[ "$status" -eq 1 ]
}

@test "detaching an alternate archive preserves the default archive and commands" {
	"$SYNC" setup --yes "$SOURCE"
	git clone -q "$SOURCE" "$TEST_ROOT/second"
	run "$SYNC" --data-dir "$TEST_ROOT/second" detach --yes all
	[ "$status" -eq 0 ]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$SOURCE" ]
	[ -L "$HOME/.local/bin/eng" ]
}
