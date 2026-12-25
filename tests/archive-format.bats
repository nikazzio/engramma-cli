#!/usr/bin/env bats
# An archive declares its format. A release leaves alone one it does not know.

load helpers

setup() {
	setup_sandbox
	export TEST_ROOT
	echo 'format = 1' >"$ENGRAMMA_DIR/engramma.toml"
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
}

teardown() {
	teardown_sandbox
}

publish_newer() {
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/publisher"
	echo 'format = 99' >"$TEST_ROOT/publisher/engramma.toml"
	echo "encrypted" >"$TEST_ROOT/publisher/workspaces/demo/docs/guide.md"
	git -C "$TEST_ROOT/publisher" commit -qam "Newer format"
	git -C "$TEST_ROOT/publisher" push -q
}

@test "a new archive declares its format" {
	run env -u ENGRAMMA_DIR "$SYNC" init "$HOME/new"
	[ "$status" -eq 0 ]
	grep -qx 'format = 1' "$HOME/new/engramma.toml"
	run "$SYNC" --data-dir "$HOME/new" check --local
	[[ "$output" != *"format"* ]]
}

@test "commits in a newer format are never applied and name the update" {
	"$SYNC" sync --yes >/dev/null
	local before command
	before="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	publish_newer
	for command in "sync --dry-run" "sync --yes" "sync demo --yes" "sync shared --yes" "sync tools --yes" "receive" "check"; do
		# shellcheck disable=SC2086 # command and options
		run "$SYNC" $command
		[ "$status" -eq 1 ] || { echo "$command: $output"; return 1; }
		[[ "$output" == *"uses format 99"*"eng update"* ]] || { echo "$command: $output"; return 1; }
		[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$before" ]
	done
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	for mode in check update; do
		"$SYNC" config set session_start "$mode" >/dev/null
		echo "{\"theme\": \"$mode\"}" >"$ENGRAMMA_CLAUDE_HOME/settings.json"
		run "$SYNC" session-start
		[ "$status" -eq 0 ]
		[[ "$output" == *"uses format 99"*"eng update"* ]]
		[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$before" ]
	done
	[ "$(cat "$NOTES/docs/guide.md")" = guide ]

	# The newer commits are known now: nothing may add work beside them.
	mv "$TEST_ROOT/archive.git" "$TEST_ROOT/away.git"
	for command in "note demo text" "new other" "add demo https://example.com/team/x.git" "save demo" "save --push-only" \
		"sync demo --yes" "sync --dry-run --local" "receive" "receive --dry-run" "diff demo" "conflicts shared" "detach demo --yes" "setup --yes"; do
		# shellcheck disable=SC2086 # command and options
		run "$SYNC" $command
		[ "$status" -eq 1 ] || { echo "$command: $output"; return 1; }
		[[ "$output" == *"uses format 99"*"eng update"* && "$output" != *"eng init"* ]] || { echo "$command: $output"; return 1; }
	done
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$before" ]
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
}

@test "a refresh that finds a newer format says so at once" {
	publish_newer
	run "$SYNC" receive --dry-run
	[ "$status" -eq 1 ]
	[[ "$output" == *"uses format 99"* && "$output" != *"to receive"* ]]
	run bash -c '"$SYNC" check --json 2>/dev/null'
	[ "$("$PYTHON" -c 'import json,sys; r=json.load(sys.stdin)["results"][0]; print(r["suggestion"], "format 99" in r["message"])' <<<"$output")" = "None True" ]
}

@test "an archive already in a newer format stops every command, in the app too" {
	echo 'format = 99' >"$ENGRAMMA_DIR/engramma.toml"
	for command in check sync receive "save demo" "diff demo" list status "note demo text" "search guide" "detach demo"; do
		# shellcheck disable=SC2086 # command and options
		run "$SYNC" $command
		[ "$status" -eq 1 ] || { echo "$command: $output"; return 1; }
		[[ "$output" == *"uses format 99"*"eng update"* ]] || { echo "$command: $output"; return 1; }
	done
	run_in_terminal 110 '\033\033' 'stty rows 34; timeout 10 "$SYNC" --color never app'
	[[ "$output" == *"Archive · Needs attention"*"uses format 99"* && "$output" != *"Connect or create an archive"* ]]
	run env -u ENGRAMMA_DIR "$SYNC" setup --yes "file://$TEST_ROOT/archive.git" "$HOME/clone"
	[ "$status" -eq 0 ]
	publish_newer
	run env -u ENGRAMMA_DIR "$SYNC" --data-dir "$HOME/clone" receive
	[ "$status" -eq 1 ]
	run env -u ENGRAMMA_DIR HOME="$TEST_ROOT/other" XDG_CONFIG_HOME="$TEST_ROOT/other/.config" "$SYNC" setup --yes "file://$TEST_ROOT/archive.git" "$TEST_ROOT/other/clone"
	[ "$status" -eq 1 ]
	[[ "$output" == *"uses format 99"* ]]
	[ ! -e "$TEST_ROOT/other/clone" ]
}

@test "an unreadable format is reported and the file is saved with the shared settings" {
	echo 'format = "one"' >"$ENGRAMMA_DIR/engramma.toml"
	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"does not declare a valid format"* ]]
	printf '# note\nformat = 1\n' >"$ENGRAMMA_DIR/engramma.toml"
	run "$SYNC" save shared
	[ "$status" -eq 0 ]
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
}
