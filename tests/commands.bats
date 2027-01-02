#!/usr/bin/env bats
# Rules that every command follows. A new command has to be added to a list here.

load helpers

# Many changes at once: plan, question, --yes.
PLANNED=("sync demo" "sync shared" "sync tools" "setup" "detach demo" "detach all --uninstall")
# One change, the one requested: --dry-run shows it.
PREVIEWED=("save demo" "save demo --no-push" "save --push-only" "receive" "repair demo alpha" "init \$TEST_ROOT/new")
# Small additions to the archive or to local preferences.
DIRECT=("note demo text" "new other" "add demo https://example.com/team/x.git" "config set theme light" "changes demo")
# Nothing changes, not even the archive.
READING=("check demo" "check" "status" "list" "search note" "diff demo" "diff demo --patch" "diff demo --repo alpha --patch" "log" "config" "agents" "integrations" "check tools" "conflicts demo" "conflicts shared")
# Checked elsewhere: a hook, the interactive app and the program update.
OTHER=(app session-start update)

setup() {
	setup_sandbox
	export ENGRAMMA_VERBOSE=0
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	"$SYNC" sync demo --yes >/dev/null
	git -C "$ENGRAMMA_DIR" commit -q --allow-empty -m "Not sent yet"
	echo change >>"$NOTES/docs/guide.md"
}

teardown() {
	teardown_sandbox
}

everything() {
	{
		find "$HOME" "$TEST_ROOT/new" -path '*/.git' -prune -o -path '*/engramma/logs' -prune -o -printf '%P %y %l %s\n' 2>/dev/null |
			grep -vxE '\.local(/state(/engramma)?)? d .*'
		git -C "$ENGRAMMA_DIR" rev-parse HEAD
		git -C "$ENGRAMMA_DIR" status --porcelain
		git -C "$TEST_ROOT/archive.git" rev-parse HEAD
		git -C "$WORKSPACE/alpha" config remote.origin.url
	} | sort
}

command_words() {
	eval "words=($1)"
}

@test "every command belongs to one list of rules" {
	local names=" ${OTHER[*]} " entry
	for entry in "${PLANNED[@]}" "${PREVIEWED[@]}" "${DIRECT[@]}" "${READING[@]}"; do
		names+="${entry%% *} "
	done
	local inventory
	inventory=$(sed -n '/^pub(crate) const COMMANDS/,/^];/p' "$BATS_TEST_DIRNAME/../src/cli/commands.rs" | sed -nE 's/^ *\(?"([a-z-]+)[ "].*/\1/p' | grep -vx eng | sort -u)
	[[ -n "$inventory" ]]
	while read -r entry; do
		[[ "$names" == *" $entry "* ]] || {
			echo "Command without rules: $entry"
			return 1
		}
	done <<<"$inventory"
}

@test "commands with many effects show a plan and change nothing without an approval" {
	local entry before words
	for entry in "${PLANNED[@]}"; do
		command_words "$entry"
		before="$(everything)"
		run "$SYNC" "${words[@]}"
		[ "$status" -eq 1 ] || { echo "$entry: $output"; return 1; }
		[[ "$output" == *"Nothing changed. Apply this plan with --yes."* ]]
		[ "$(everything)" = "$before" ] || { echo "Changed by: $entry"; return 1; }
		run "$SYNC" "${words[@]}" --dry-run
		[ "$(everything)" = "$before" ] || { echo "Changed by preview: $entry"; return 1; }
		run "$SYNC" "${words[@]}" --dry-run --yes
		[ "$status" -eq 2 ] || { echo "$entry accepts --dry-run with --yes"; return 1; }
	done
	run "$SYNC" detach demo --yes
	[ "$status" -eq 0 ]
	[ "$(everything)" != "$before" ]
}

@test "in a terminal a refused plan changes nothing" {
	local entry before
	before="$(everything)"
	for entry in "detach demo" "setup --agents none" "sync shared"; do
		export entry
		run_in_terminal 110 'n\n' 'timeout 10 "$SYNC" $entry'
		[[ "$output" == *"[y"*"Nothing changed"* ]] || { echo "$entry: $output"; return 1; }
		[ "$(everything)" = "$before" ] || { echo "Changed by: $entry"; return 1; }
	done
}

@test "--non-interactive alone approves no plan, with or without a terminal" {
	local entry before words
	before="$(everything)"
	for entry in "${PLANNED[@]}"; do
		command_words "$entry"
		run "$SYNC" "${words[@]}" --non-interactive
		[ "$status" -eq 1 ] || { echo "$entry: $output"; return 1; }
		[[ "$output" == *"Nothing changed. Apply this plan with --yes."* ]] || { echo "$entry: $output"; return 1; }
		[ "$(everything)" = "$before" ] || { echo "Changed by: $entry"; return 1; }
		export entry
		run_in_terminal 110 '' 'timeout 10 "$SYNC" $entry --non-interactive'
		[ "$status" -eq 1 ] || { echo "$entry in a terminal: $output"; return 1; }
		[[ "$output" == *"Nothing changed. Apply this plan with --yes."* ]] || { echo "$entry: $output"; return 1; }
		[[ "$output" != *"[y/N]"* ]] || { echo "$entry asked: $output"; return 1; }
		[ "$(everything)" = "$before" ] || { echo "Changed in a terminal by: $entry"; return 1; }
	done
}

@test "--yes with --non-interactive applies a plan without asking" {
	local entry before
	for entry in "${PLANNED[@]}"; do
		before="$(everything)"
		# The shared sync before it left a plain setup nothing to do.
		[[ "$entry" != setup ]] || entry="setup --agents none"
		export entry
		run_in_terminal 110 '' 'timeout 20 "$SYNC" $entry --yes --non-interactive'
		[ "$status" -eq 0 ] || { echo "$entry: $output"; return 1; }
		[[ "$output" != *"[y/N]"* && "$output" != *"Nothing changed. Apply"* ]] || { echo "$entry: $output"; return 1; }
		# The shared files of this archive hold no program to install.
		[[ "$entry" == "sync tools" ]] || [ "$(everything)" != "$before" ] || { echo "Not applied: $entry"; return 1; }
	done
}

@test "commands with one effect can be previewed" {
	local entry before words
	for entry in "${PREVIEWED[@]}"; do
		command_words "$entry"
		before="$(everything)"
		run "$SYNC" "${words[@]}" --dry-run
		[ "$status" -eq 0 ] || { echo "$entry: $output"; return 1; }
		[ "$(everything)" = "$before" ] || { echo "Changed by preview: $entry"; return 1; }
	done
	run "$SYNC" save demo --dry-run
	[[ "$output" == *"commit 1 file"*"docs/guide.md"*"push 2 commits"* ]]
}

@test "reading commands change nothing" {
	local entry before words
	before="$(everything)"
	for entry in "${READING[@]}"; do
		command_words "$entry"
		run "$SYNC" "${words[@]}"
		[ "$status" -ne 2 ] || { echo "$entry: $output"; return 1; }
		[ "$(everything)" = "$before" ] || { echo "Changed by: $entry"; return 1; }
	done
}

@test "JSON output is one document whose status matches the exit code" {
	local entry words code
	for entry in "check demo" "status" "list" "search note" "diff demo --patch" "receive --dry-run" "receive" "repair demo alpha" "sync demo" "sync demo --yes" "sync shared" "sync shared --yes" "save demo --dry-run" "save demo" "save --push-only"; do
		command_words "$entry"
		code=0
		"$SYNC" "${words[@]}" --json >"$TEST_ROOT/out" 2>/dev/null || code=$?
		"$PYTHON" - "$TEST_ROOT/out" "$code" "$entry" <<'PY' || return 1
import json, sys
document = json.load(open(sys.argv[1]))
assert document["format"].startswith("engramma."), sys.argv[3]
assert document["version"] == 1, sys.argv[3]
if "exit_status" in document:
    assert document["exit_status"] == int(sys.argv[2]), (sys.argv[3], document)
    assert document["ok"] == (int(sys.argv[2]) == 0), sys.argv[3]
PY
	done
}

@test "conflicts lists both versions, keeps the chosen one and saves the originals" {
	rm "$WORKSPACE/docs"
	mkdir "$WORKSPACE/docs"
	echo "computer version" >"$WORKSPACE/docs/guide.md"
	run "$SYNC" check demo --local --json
	[[ "$output" == *'"suggestion": "eng conflicts demo"'*'"solved_by": "conflicts"'* ]]
	run "$SYNC" conflicts demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"1 file in demo"*"docs/guide.md"*"--keep archive|computer"* ]]
	run "$SYNC" conflicts demo --keep computer "$WORKSPACE/docs/guide.md"
	[ "$status" -eq 0 ]
	[ "$(cat "$NOTES/docs/guide.md")" = "computer version" ]
	grep -rq change "$XDG_STATE_HOME/engramma/backup"
	run "$SYNC" conflicts demo
	[ "$status" -eq 0 ]
	run "$SYNC" resolve demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"No conflicts in demo"* ]]

	echo "archive version" >"$NOTES/docs/guide.md"
	run_in_terminal 140 '\033[D\033[B\033[B\033[B\033[Bc/docs\tv\t\n\033[C\n\033[D\033[D\033\033' 'stty rows 34; timeout 12 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Choose version"*"Archive"*"This computer"*"- archive version"*"+ computer version"*"Kept the version from the archive"* ]]
	[ "$(cat "$WORKSPACE/docs/guide.md")" = "archive version" ]
}

@test "the app syncs the shared files after showing the plan" {
	[ ! -L "$HOME/.local/bin/eng" ]
	run_in_terminal 140 '\033[D\033[B\033[B\033[Bs\033[D\033[D\033\033' 'stty rows 34; timeout 12 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync preview"*"Apply the shared files"*"Apply sync to the shared files"* ]]
	[ ! -L "$HOME/.local/bin/eng" ]
	run_in_terminal 140 '\033[D\033[B\033[B\033[Bs\033[C\n\033[D\033\033' 'stty rows 34; timeout 15 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync results"*"changed"* ]]
	[ -L "$HOME/.local/bin/eng" ]
}

# Another computer sends a new shared file after the plan was computed.
publish_shared_file() {
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/publisher"
	mkdir -p "$TEST_ROOT/publisher/shared"
	echo new >"$TEST_ROOT/publisher/shared/published.md"
	MANIFEST="$TEST_ROOT/publisher/engramma.toml" add_link published.md '${HOME}/published.md'
	git -C "$TEST_ROOT/publisher" add .
	git -C "$TEST_ROOT/publisher" commit -qm "Publish a shared file"
	git -C "$TEST_ROOT/publisher" push -q
	git -C "$ENGRAMMA_DIR" reset -q --hard '@{upstream}'
}

@test "sync shared asks again when receiving changes the approved plan" {
	publish_shared_file
	run_in_terminal 140 'y\nn\n' 'timeout 15 "$SYNC" sync shared'
	[[ "$(terminal_text)" == *"[d] details"*"The archive changed after the plan"*"shared files"*"[d] details"*"Nothing changed"* ]]
	[ -f "$ENGRAMMA_DIR/shared/published.md" ]
	[ ! -e "$HOME/published.md" ]
	[ ! -L "$HOME/.local/bin/eng" ]
}

@test "the app shows a new plan when receiving changes the approved one" {
	publish_shared_file
	run_in_terminal 140 '\033[B\033[Bs\033[C\n\033[D\033[D\033\033' 'stty rows 34; timeout 15 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"The archive changed. This is the new plan"* ]]
	[ ! -e "$HOME/published.md" ]
	[ ! -L "$HOME/.local/bin/eng" ]
}

@test "conflicts never replaces a file inside a Git directory" {
	mkdir -p "$ENGRAMMA_DIR/shared"
	git init -q "$HOME/project"
	echo "archive version" >"$ENGRAMMA_DIR/shared/exclude"
	echo "computer version" >"$HOME/project/.git/info/exclude"
	add_link 'exclude' '${HOME}/project/.git/info/exclude'
	run "$SYNC" conflicts shared --keep archive "$HOME/project/.git/info/exclude"
	[ "$status" -eq 1 ]
	[[ "$output" == *"belongs to the project or to Git"* ]]
	[ "$(cat "$HOME/project/.git/info/exclude")" = "computer version" ]
}

@test "timings leave check JSON intact and keep private paths out of the report" {
	"$SYNC" check demo --json --timings >"$TEST_ROOT/document" 2>"$TEST_ROOT/timings" || [ "$?" -eq 1 ]
	"$PYTHON" -m json.tool "$TEST_ROOT/document" >/dev/null
	grep -q 'Workspace inspection' "$TEST_ROOT/timings"
	grep -q 'Waiting for input' "$TEST_ROOT/timings"
	! grep -Fq "$HOME" "$TEST_ROOT/timings"
}
