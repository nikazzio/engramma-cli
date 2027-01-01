#!/usr/bin/env bats
# engramma.toml and workspace.toml: what a wrong value stops and what it leaves alone.

load helpers

setup() {
	setup_sandbox
	export TEST_ROOT
	mkdir -p "$WORKSPACE"
}

teardown() {
	teardown_sandbox
}

archive_remote() {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
}

# A second workspace whose file has a wrong value on line 3.
break_other_workspace() {
	mkdir -p "$ENGRAMMA_DIR/workspaces/broken"
	printf '# mine\n[repos]\n"../x" = "https://user:secret@example.com/x.git"\n' >"$ENGRAMMA_DIR/workspaces/broken/workspace.toml"
	ERROR='workspaces/broken/workspace.toml, line 3: repos.../x: not a valid folder name'
}

@test "a workspace that cannot be read does not stop the others" {
	break_other_workspace
	archive_remote
	run "$SYNC" sync --dry-run
	[ "$status" -eq 1 ]
	[[ "$output" == *"$ERROR"* && "$output" == *"clone"* ]]
	[ ! -e "$WORKSPACE/alpha" ]
	run "$SYNC" sync --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"$ERROR"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	run "$SYNC" sync demo --yes
	[ "$status" -eq 0 ]

	run "$SYNC" check --local
	[ "$status" -eq 1 ]
	[[ "$output" == *"$ERROR"* && "$output" == *"alpha  develop"* ]]
	run bash -c '"$SYNC" check --local --json 2>/dev/null'
	[[ "$output" == *"$ERROR"* && "$output" == *'"repo": "alpha"'* ]]
	run "$SYNC" list
	[ "$status" -eq 1 ]
	[[ "$output" == *"broken"*"needs attention"*"demo"*"alpha"*"$ERROR"* ]]
	run "$SYNC" status
	[ "$status" -eq 1 ]
	[[ "$output" == *"1 workspace · 2 repos"*"$ERROR"* ]]
	run "$SYNC" check tools --local
	[[ "$output" == *"$ERROR"* ]]
	run_in_terminal 140 '\033[D\033\033' 'stty rows 40; timeout 10 "$SYNC" --color never app'
	[[ "$output" == *"broken · Needs attention"* && "$output" == *"demo"* ]]
	run "$SYNC" detach all --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"$ERROR"* ]]
	[ ! -L "$WORKSPACE/docs" ]
}

@test "an operation on a workspace that cannot be read stops before any change" {
	break_other_workspace
	archive_remote
	for command in "sync broken --yes" "check broken --local" "detach broken --yes" "note broken alpha text" "add broken https://example.com/y.git" "conflicts broken" "repair broken alpha"; do
		# shellcheck disable=SC2086 # command and options
		run "$SYNC" $command
		[ "$status" -eq 1 ] || { echo "$command: $output"; return 1; }
		[[ "$output" == *"$ERROR"* && "$output" != *secret* ]] || { echo "$command: $output"; return 1; }
	done
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
	[ ! -e "$HOME/workspace/broken" ]
}

@test "two workspaces of workspace.toml that claim one directory stop both" {
	mkdir -p "$ENGRAMMA_DIR/workspaces/other/docs"
	printf 'location = "demo"\n[repos]\ngamma = "%s"\n' "$(remote_path beta)" >"$ENGRAMMA_DIR/workspaces/other/workspace.toml"
	run "$SYNC" sync demo --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"contested destination"*"between demo and other"* ]]
	[ ! -e "$WORKSPACE/alpha" ]
	printf 'location = "demo"\nclaude_memory = false\n[repos]\nalpha = "%s"\n' "$(remote_path beta)" >"$ENGRAMMA_DIR/workspaces/other/workspace.toml"
	rm -r "$ENGRAMMA_DIR/workspaces/other/docs"
	run "$SYNC" check demo --local
	[ "$status" -eq 1 ]
	[[ "$output" == *"contested destination ~/workspace/demo/alpha between demo/alpha and other/alpha"* ]]
}

@test "a branch that Git refuses is reported before any clone" {
	sed -i "s#^beta = .*#beta = { url = \"$(remote_path beta)\", branch = \"release..x\" }#" "$NOTES/workspace.toml"
	for command in "sync demo --yes" "check demo --local"; do
		# shellcheck disable=SC2086 # command and options
		run "$SYNC" $command
		[ "$status" -eq 1 ]
		[[ "$output" == *"demo: invalid branch of beta in "*"workspace.toml"* ]]
	done
	[ ! -e "$WORKSPACE/alpha" ]
}

@test "check names the unknown keys and their file without failing" {
	printf '\n[agents]\ndefault = []\ndefualt = 1\n' >>"$ENGRAMMA_DIR/engramma.toml"
	sed -i '1i loction = "demo"' "$NOTES/workspace.toml"
	"$SYNC" sync --yes >/dev/null
	run "$SYNC" check --local
	[ "$status" -eq 0 ]
	[[ "$output" == *"engramma.toml, line 5: unknown key agents.defualt"* ]]
	[[ "$output" == *"workspaces/demo/workspace.toml, line 1: unknown key loction"* ]]
}

@test "a wrong engramma.toml stops with its line, and receive brings the correction" {
	archive_remote
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/publisher"
	printf 'format = 1\n[requires]\ntool = ["private-value"]\n' >"$ENGRAMMA_DIR/engramma.toml"
	git -C "$ENGRAMMA_DIR" commit -qam "Wrong value"
	git -C "$ENGRAMMA_DIR" push -q
	git -C "$TEST_ROOT/publisher" pull -q
	printf 'format = 1\n[requires]\ngit = "private-value"\n' >"$TEST_ROOT/publisher/engramma.toml"
	git -C "$TEST_ROOT/publisher" commit -qam "Correct value"
	git -C "$TEST_ROOT/publisher" push -q
	for command in check "sync --yes" list "save shared"; do
		# shellcheck disable=SC2086 # command and options
		run "$SYNC" $command
		[ "$status" -eq 1 ]
		[[ "$output" == *"engramma.toml, line 3: requires.tool: needs a table"* && "$output" != *private-value* ]]
	done
	run "$SYNC" receive --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 commit to receive"*"engramma.toml"* ]]
	run "$SYNC" receive
	[ "$status" -eq 0 ]
	run "$SYNC" list
	[ "$status" -eq 0 ]
}

@test "a session start that receives a wrong engramma.toml says why and changes nothing else" {
	archive_remote
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/publisher"
	printf 'format = 1\n[agents]\ndefault = ["robot"]\n' >"$TEST_ROOT/publisher/engramma.toml"
	git -C "$TEST_ROOT/publisher" commit -qam "Wrong value"
	git -C "$TEST_ROOT/publisher" push -q
	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[[ "$output" == *"engramma: engramma.toml, line 3: agents.default: needs claude, codex or copilot"* ]]
}

@test "the text of a requirement stays out of JSON and logs, also for a missing hook" {
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	archive_table requires 'helper = "install-private-value"'
	echo '{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "~/.claude/hooks/helper-hook.sh"}]}]}}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	run "$SYNC" check shared --local
	[[ "$output" == *"helper-hook.sh: file does not exist, it comes with helper"*"install helper: install-private-value"* ]]
	run bash -c '"$SYNC" check shared --local --json 2>/dev/null'
	[[ "$output" == *"it comes with helper"* && "$output" != *private-value* ]]
	refute grep -rq private-value "$XDG_STATE_HOME/engramma/logs"
}

@test "the completions read the names from the archive" {
	archive_table integrations 'boost = {}' 'terminal = {}'
	run "$SYNC" --manifest-candidates repos demo
	[ "$output" = $'alpha\nbeta' ]
	run "$SYNC" --manifest-candidates integrations
	[ "$output" = $'boost\nterminal' ]
	run "$SYNC" --manifest-candidates repos ../demo
	[ "$status" -eq 2 ]
	mkdir -p "$HOME/.local/bin"
	ln -s "$SYNC" "$HOME/.local/bin/eng"
	# shellcheck disable=SC2016 # expanded by the inner shell
	run bash -c 'source "$1"; complete_words() { COMP_WORDS=("$@"); COMP_CWORD=$(($# - 1)); _eng; echo "${COMPREPLY[*]}"; }
		complete_words eng sync demo --repo ""; complete_words eng setup --integrations t' _ "$TEST_PROGRAM_ROOT/completions/eng.bash"
	[ "$output" = $'alpha beta\nterminal' ]
}

@test "a name with a command in it never runs when Tab completes it" {
	printf '"x$(touch pwned)" = "https://example.com/x.git"\n' >>"$NOTES/workspace.toml"
	mkdir -p "$TEST_ROOT/tab" "$HOME/.local/bin"
	cd "$TEST_ROOT/tab"
	run "$SYNC" --manifest-candidates repos demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"workspace.toml, line 7: "*"not a valid folder name"* ]]
	# shellcheck disable=SC2016 # expanded by the inner shell
	local complete='source "$1"; shift; COMP_WORDS=("$@"); COMP_CWORD=$(($# - 1)); _eng; printf "%s\n" "${COMPREPLY[@]}"'
	local completions="$TEST_PROGRAM_ROOT/completions/eng.bash"
	ln -s "$SYNC" "$HOME/.local/bin/eng"
	run bash -c "$complete" _ "$completions" eng sync demo --repo ""
	[ -z "$output" ]

	# The completion does not trust the names of the program or of the folders either.
	rm "$HOME/.local/bin/eng"
	mkdir -p "$TEST_ROOT/names/workspaces/x\$(touch pwned)"
	# shellcheck disable=SC2016 # a name, not a command
	printf '#!/bin/sh\ncase "$*" in *--print-data-dir) echo "%s" ;; *) echo '"'"'x$(touch pwned)'"'"' ;; esac\n' "$TEST_ROOT/names" >"$HOME/.local/bin/eng"
	chmod +x "$HOME/.local/bin/eng"
	local arguments
	for arguments in "sync demo --repo" "setup --integrations" "search --workspace" "save --push-only --run" "sync" "note" "log" "detach" "config get" "config set theme" ""; do
		# shellcheck disable=SC2086 # words of the command
		run bash -c "$complete" _ "$completions" eng $arguments x
		[ "$output" = 'x\$\(touch\ pwned\)' ] || { echo "$arguments: $output"; return 1; }
	done
	[ -z "$(ls -A)" ]
}

@test "a broken file received from the remote does not lock the commands that can bring the correction" {
	archive_remote
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/other"
	printf 'format = 1\nlinks = [\n' >"$TEST_ROOT/other/engramma.toml"
	git -C "$TEST_ROOT/other" commit -qam broken
	git -C "$TEST_ROOT/other" push -q
	run "$SYNC" receive
	[ "$status" -eq 1 ]
	[[ "$output" == *"On the remote, engramma.toml, line 2"* ]]
	run "$SYNC" check demo --local
	[[ "$output" == *"On the remote, engramma.toml, line 2"* && "$output" != *"eng update"* ]]
	run "$SYNC" list
	[ "$status" -eq 0 ]
	git -C "$TEST_ROOT/other" revert --no-edit HEAD >/dev/null
	git -C "$TEST_ROOT/other" push -q
	run "$SYNC" receive
	[ "$status" -eq 0 ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$(git -C "$TEST_ROOT/other" rev-parse HEAD)" ]
}

@test "a workspace that lost its file is never taken for an empty one" {
	"$SYNC" sync demo --yes >/dev/null
	mv "$NOTES/workspace.toml" "$TEST_ROOT/workspace.toml"
	for command in "list" "check --local" "detach demo --yes" "detach all --yes" "sync demo --yes"; do
		# shellcheck disable=SC2086 # command and options
		run "$SYNC" $command
		[ "$status" -eq 1 ] || { echo "$command: $output"; return 1; }
		[[ "$output" == *"workspaces/demo/workspace.toml: is missing"* ]] || { echo "$command: $output"; return 1; }
	done
	[ -L "$WORKSPACE/docs" ]
}

@test "the agents change only when every workspace can be read" {
	mkdir -p "$ENGRAMMA_DIR/shared/claude"
	echo rules >"$ENGRAMMA_DIR/shared/claude/CLAUDE.md"
	printf '[[links]]\nfile = "claude/CLAUDE.md"\nto = "${CLAUDE_HOME}/CLAUDE.md"\n' >>"$ENGRAMMA_DIR/engramma.toml"
	"$SYNC" sync demo shared --yes >/dev/null || "$SYNC" sync shared --yes >/dev/null
	[ -L "$ENGRAMMA_CLAUDE_HOME/CLAUDE.md" ]
	break_other_workspace
	run "$SYNC" setup --agents none --yes
	[ "$status" -eq 1 ]
	[ -L "$ENGRAMMA_CLAUDE_HOME/CLAUDE.md" ]
}

@test "install texts of Codex and of the integrations stay on the screen" {
	mkdir -p "$HOME/.local/bin" "$HOME/.codex"
	printf '#!/bin/sh\nexit 0\n' >"$HOME/.local/bin/codex"
	chmod +x "$HOME/.local/bin/codex"
	cat >>"$ENGRAMMA_DIR/engramma.toml" <<'TOML'
[agents]
default = ["claude", "codex"]
[integrations]
boost = { hooks = "boost-hook", install = "PRIVATE-hook" }
[codex.skills]
sample = { install = "PRIVATE-skill", note = "PRIVATE-note" }
[codex.paths]
"~/.codex/part" = { install = "PRIVATE-path" }
TOML
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	echo '{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"~/.claude/hooks/boost-hook.sh"}]}]}}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	run "$SYNC" check --local
	[[ "$output" == *PRIVATE-hook* && "$output" == *PRIVATE-skill*PRIVATE-note* && "$output" == *PRIVATE-path* ]]
	run bash -c '"$SYNC" check --local --json 2>&1'
	[[ "$output" == *"boost-hook"* && "$output" == *"sample"* && "$output" != *PRIVATE* ]]
	refute grep -r PRIVATE "$XDG_STATE_HOME/engramma"
}

@test "a file without read permission is named" {
	[ "$(id -u)" -ne 0 ] || skip "root reads every file"
	chmod 000 "$NOTES/workspace.toml"
	run "$SYNC" list
	[ "$status" -eq 1 ]
	[[ "$output" == *"workspaces/demo/workspace.toml: Permission denied"* ]]
}
