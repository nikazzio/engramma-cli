#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	unset ENGRAMMA_VERBOSE
}

teardown() {
	teardown_sandbox
}

log_files() {
	find "$HOME/.local/state/engramma/logs" -name '*.log' | sort
}

@test "in a terminal the live zone shows the progress and gives the cursor back" {
	run_in_terminal 100 "" '"$SYNC" sync demo'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?25l'* ]]
	[[ "$output" == *"/2 repo · "* ]]
	[[ "$output" == *"all in place"* ]]
	# The zone is erased and the cursor shown again after the last line.
	[[ "${output##*all in place}" == *$'\e[?25h'* ]]
	[[ "${output##*$'\e[?25h'}" != *"repo · "* ]]
}

@test "the lines of the live zone are cut to the width of the terminal" {
	run_in_terminal 40 "" '"$SYNC" sync demo'
	[ "$status" -eq 0 ]
	[[ "$output" == *"…"* ]]
}

@test "outside a terminal the output has no control codes, even with colors allowed" {
	run env -u NO_COLOR "$SYNC" sync demo
	[ "$status" -eq 0 ]
	[[ "$output" != *$'\e'* ]]
	[[ "$output" == *"all in place"* ]]
}

@test "Ctrl+C stops the zone, gives the cursor back and stops the repo jobs" {
	command -v script >/dev/null || skip "script not installed"
	"$SYNC" sync demo >/dev/null
	use_slow_fetch 5
	# Ctrl+C to engramma in the foreground, as the user presses it, once a fetch has
	# started however slow the machine is. A command started with & would ignore it,
	# and so does a CI runner that starts its jobs with SIGINT ignored: env resets it.
	export TEST_ROOT
	run_in_terminal 100 "" '(for i in $(seq 100); do [ -e "$TEST_ROOT/slow/fetching" ] && break; sleep 0.1; done; sleep 0.3; kill -INT "$(cat "$TEST_ROOT/eng.pid")") & sh -c "echo \$\$ >\"$TEST_ROOT/eng.pid\"; exec env --default-signal=INT \"$SYNC\" sync demo"; echo "exit $?"'
	echo "$output"
	[[ "$output" == *"exit 130"* ]]
	[[ "${output##*repo · }" == *$'\e[?25h'* ]]
	sleep 0.3
	! pgrep -f "$TEST_ROOT/slow/git" >/dev/null
}

@test "a question about merged branches stops the zone and is shown with its block" {
	"$SYNC" sync demo >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/one
	git -C "$WORKSPACE/beta" branch issue/two
	git -C "$WORKSPACE/beta" switch --quiet -c feat/local
	git -C "$WORKSPACE/beta" push --quiet -u origin feat/local
	git -C "$WORKSPACE/beta" commit --quiet --allow-empty -m "work never pushed"
	git -C "$WORKSPACE/beta" switch --quiet main
	git -C "$(remote_path beta)" branch --quiet -D feat/local

	run_in_terminal 100 'c\nn\ny\n' '"$SYNC" sync demo'
	[ "$status" -eq 0 ]
	[[ "$output" == *"left "*"feat/local"*": commits not on the remote"* ]]
	git -C "$WORKSPACE/beta" rev-parse --verify --quiet refs/heads/feat/local
	[[ "$output" == *"issue/one"*"merged into main"* ]]
	[[ "$output" == *"feat/local"*"removed from the remote"*"commits not on the remote"* ]]
	[[ "$output" == *"Delete these local branches, their commits are on the remote: alpha: issue/one · beta: issue/two?"* ]]
	[[ "$output" == *"alpha: delete the local branches issue/one? [y/N]"*"beta: delete the local branches issue/two? [y/N]"* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/one
	! git -C "$WORKSPACE/beta" rev-parse --verify --quiet refs/heads/issue/two
}

@test "every run leaves a full log without colors, with the lines hidden without -v" {
	run_in_terminal 100 "" '"$SYNC" sync demo'
	[ "$status" -eq 0 ]
	local log
	log="$(log_files | tail -n 1)"
	grep -q 'localhost.demo.test in the hosts file' "$log"
	grep -q 'all in place' "$log"
	! grep -q $'\e' "$log"

	run "$SYNC" sync demo
	[[ "$output" != *"localhost.demo.test in the hosts file"* ]]
	grep -q 'localhost.demo.test in the hosts file' "$(log_files | tail -n 1)"
}

@test "Git errors stay on screen and the last 20 logs keep the failure status" {
	mkdir -p "$HOME/.local/state/engramma/logs"
	for day in $(seq -w 1 25); do
		touch "$HOME/.local/state/engramma/logs/2020-01-$day-000000.log"
	done
	echo "broken $TEST_ROOT/remotes/missing.git" >>"$NOTES/repos.txt"

	run "$SYNC" sync demo
	[ "$status" -eq 1 ]
	[ "$(log_files | wc -l)" -eq 20 ]
	[[ "$output" == *"fatal"*"missing.git"* ]]
	grep -q "missing.git" "$(log_files | tail -n 1)"
	grep -q "git clone failed (exit 128)" "$(log_files | tail -n 1)"
	! grep -q "fatal" "$(log_files | tail -n 1)"
}

@test "outcome labels end in one column on the right, long lines keep it after the text" {
	export ENGRAMMA_VERBOSE=1
	run "$SYNC" check demo
	local line
	line="$(grep -E '^ +git +\[  OK  \]$' <<<"$output")"
	[ "${#line}" -eq 80 ]
	[[ "$output" =~ " demo  ~/workspace/demo  · "[0-9]+" to fix "·+" [ FAIL ]" ]]
	[[ "$output" =~ "symlink missing  [ WARN ]" ]] || [[ "$output" =~ "symlink missing "\ +"[ WARN ]" ]]
}

@test "in a tall terminal results are printed only once" {
	command -v script >/dev/null || skip "script not installed"
	run env -u CI -u NO_COLOR TERM=xterm-256color script -qec "stty rows 40 cols 100; \"$SYNC\" sync demo" /dev/null
	[ "$status" -eq 0 ]
	[[ ! "$output" =~ $'\e['[0-9]+";"[0-9]+"r" ]]
	[ "$(grep -o 'WORKSPACE' <<<"$output" | wc -l)" -eq 1 ]
	[ "$(grep -o 'set up this computer' <<<"$output" | wc -l)" -eq 1 ]
	[[ "$output" == *"archive"*"demo"*"alpha"*"all in place"* ]]
}

@test "in a short terminal the header scrolls with the rest" {
	command -v script >/dev/null || skip "script not installed"
	run env -u CI -u NO_COLOR TERM=xterm-256color script -qec "stty rows 14 cols 100; \"$SYNC\" sync demo" /dev/null
	[ "$status" -eq 0 ]
	[[ ! "$output" =~ $'\e['[0-9]+";"[0-9]+"r" ]]
	[[ "$output" == *"all in place"* ]]
}

@test "without -v a block with only warnings is one line, and the summary lists them" {
	"$SYNC" sync demo >/dev/null
	echo new >"$WORKSPACE/alpha/new.txt"

	run "$SYNC" check
	body="${output%%────*}"
	[[ "$body" == *"THIS COMPUTER"*"AGENTS"*"WORKSPACE"* ]]
	[[ "$body" == *"demo"*"1 warning"* ]]
	[[ "$body" != *"1 uncommitted file"* ]]
	[[ "$output" == *"demo/alpha"*"1 uncommitted file"* ]]
}

@test "a workspace named on the command line shows its details" {
	"$SYNC" sync demo >/dev/null
	echo new >"$WORKSPACE/alpha/new.txt"

	run "$SYNC" check demo
	[[ "${output%%────*}" == *"1 uncommitted file"* ]]
}

@test "the command that fixes a problem is shown under it in the summary" {
	mkdir -p "$TEST_ROOT/bin" "$HOME/.codex"
	printf '#!/bin/sh\nexit 0\n' >"$TEST_ROOT/bin/codex"
	chmod +x "$TEST_ROOT/bin/codex"
	mkdir -p "$ENGRAMMA_DIR/global/codex"
	echo codex >"$ENGRAMMA_DIR/global/requires.txt"
	echo 'skill absent  # install-the-skill' >"$ENGRAMMA_DIR/global/codex/plugins.txt"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[[ "$output" == *"skill absent missing in Codex"$'\n'*"> install-the-skill"* ]]
	[[ "$output" == *" to fix"* ]]
	[[ "$output" != *"eng sync fixes the automatic ones"* ]]
}

# ── standard and verbose output ──────────────────────────────────────────────

@test "the standard output names a problem once, in the summary, not in the block too" {
	run "$SYNC" check demo
	[ "$status" -eq 1 ]
	local first rest
	first="$(grep -c "workspace memory" <<<"$output")"
	[ "$first" -ge 1 ]
	run "$SYNC" check
	[ "$status" -eq 1 ]
	[ "$(grep -c "eng command: symlink missing" <<<"$output")" -eq 1 ]
}

@test "the standard output is a line of title, without the logo, except for setup" {
	run "$SYNC" check
	[[ "$output" != *"┏━╸┏┓╻"* ]]
	run "$SYNC" setup -n
	[[ "$output" == *"┏━╸┏┓╻"* ]]
}

@test "verbose output keeps the logo and the labelled badges" {
	run "$SYNC" check -v
	[[ "$output" == *"┏━╸┏┓╻"* ]]
	[[ "$output" == *"[ OK ]"* || "$output" == *"[ WARN ]"* ]]
}

@test "icons are ASCII outside a terminal and follow ENGRAMMA_ICONS" {
	run "$SYNC" check
	[[ "$output" != *"✖"* && "$output" != *$'\xef\x80\x8d'* ]]
	run env ENGRAMMA_ICONS=unicode "$SYNC" check
	[[ "$output" == *"✖"* ]]
	run env ENGRAMMA_ICONS=nerd "$SYNC" check
	[[ "$output" == *$'\xef\x80\x8d'* ]]
}

@test "the configuration file picks the icon set and an unknown name falls back" {
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	printf 'icons = unicode\n' >"$XDG_CONFIG_HOME/engramma/config"
	run "$SYNC" check
	[[ "$output" == *"✖"* ]]
	printf 'icons = emoji\n' >"$XDG_CONFIG_HOME/engramma/config"
	run "$SYNC" check
	[[ "$output" != *"✖"* ]]
}

@test "links to another copy of the program are one problem with its command" {
	mkdir -p "$HOME/.local/bin" "$TEST_ROOT/other"
	: >"$TEST_ROOT/other/sync.sh"
	ln -s "$TEST_ROOT/other/sync.sh" "$HOME/.local/bin/eng"
	ln -s "$TEST_ROOT/other/sync.sh" "$HOME/.local/bin/engramma"
	run "$SYNC" check
	[ "$(grep -c "another copy of the program" <<<"$output")" -eq 1 ]
	[[ "$output" == *"ln -sfn"* ]]
	[ "$(readlink "$HOME/.local/bin/eng")" = "$TEST_ROOT/other/sync.sh" ]
}

@test "the log path is shown when something is wrong, not when all is well" {
	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"log: ~/.local/state/engramma/logs/"* ]]
	"$SYNC" sync demo >/dev/null
	run "$SYNC" check demo
	[[ "$output" != *"log: ~"* ]]
}

@test "plain disables control codes in a terminal" {
	run_in_terminal 90 "" '"$SYNC" sync demo --plain --non-interactive'
	[ "$status" -eq 0 ]
	[[ "$output" != *$'\e'* ]]
	[[ "$output" == *"all in place"* ]]
}

@test "warnings are visible and do not report an all-clear" {
	"$SYNC" sync demo >/dev/null
	echo dummy >"$WORKSPACE/alpha/local.txt"
	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"done with warnings"* ]]
	[[ "$output" != *"all in place"* ]]
}

@test "the header shows the version, the agents, Claude memory sync and the session-start hook" {
	mkdir -p "$HOME/.local/bin"
	printf '#!/bin/sh\nexit 0\n' >"$HOME/.local/bin/claude"
	cp "$HOME/.local/bin/claude" "$HOME/.local/bin/codex"
	chmod +x "$HOME/.local/bin/"{claude,codex}
	"$SYNC" setup --agents claude --claude-memory off >/dev/null
	run "$SYNC" check
	[[ "$output" == *"v$(cat "$BATS_TEST_DIRNAME/../VERSION") · agents claude · Claude memory sync off · session start manual (hook off)"* ]]

	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	echo '{"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": "[ ! -x ~/.local/bin/engramma ] || ~/.local/bin/engramma session-start"}]}]}}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	run "$SYNC" check
	[[ "$output" == *"· session start manual (hook on)"* ]]

	"$SYNC" setup --agents codex >/dev/null
	run "$SYNC" check
	[[ "$output" == *"· agents codex"* && "$output" != *"Claude memory sync"* ]]
}

@test "a group of repos with the same outcome names every repo" {
	local name
	for name in repository-one repository-two repository-three repository-four; do
		make_remote "$name" main
		echo "$name $(remote_path "$name")" >>"$NOTES/repos.txt"
	done
	"$SYNC" sync demo >/dev/null
	run "$SYNC" sync demo
	[ "$status" -eq 0 ]
	[[ "$output" != *" +"[0-9]* ]]
	for name in alpha beta repository-one repository-two repository-three repository-four; do
		[[ "$output" == *"$name"* ]]
	done
	[[ "$output" == *"repository-two,"*"already up to date"*$'\n'*"repository-three, repository-four"* ]]
}

@test "live sync names a repository waiting for the remote and shows its elapsed seconds" {
	"$SYNC" sync demo >/dev/null
	use_slow_fetch 2
	run_in_terminal 110 '' '"$SYNC" sync demo'
	[ "$status" -eq 0 ]
	[[ "$output" == *"waiting for remote"* ]]
	[[ "$output" =~ demo/(alpha|beta).*waiting\ for\ remote ]]
}

@test "the summary lists what changed and groups the messages by kind, each place on its own line" {
	run "$SYNC" sync demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"changed ("*")"*"demo/alpha"*"demo/beta"* ]]

	echo change >"$WORKSPACE/alpha/new.txt"
	run "$SYNC" check
	[[ "$output" != *"changed ("* ]]
	[[ "$output" == *"local changes and outdated repos ("*$'\n'"   demo/alpha"$'\n'"     1 uncommitted file"* ]]
}

@test "the log omits the longer of two overlapping private values, and plain output shows tool output" {
	run bash -c 'PLAIN=true NON_INTERACTIVE=true JSON_OUTPUT=false LIB_DIR="$1/lib"
		source "$1/lib/config.sh"; source "$1/lib/ui.sh"
		exec {LOG_FD}>"$2"
		keep_off_log "curl https://x.test/i | bash"
		keep_off_log "curl https://x.test/i | bash -s -- --token SECRET"
		log_line "run curl https://x.test/i | bash -s -- --token SECRET"
		show_tool_output "$(printf "first line\nsecond line")"' _ "$BATS_TEST_DIRNAME/.." "$TEST_ROOT/log"
	[ "$status" -eq 0 ]
	[[ "$output" == *"first line"*"second line"* ]]
	[ "$(cat "$TEST_ROOT/log")" = "run [omitted]" ]
}

@test "before the first commit the index alone says whether a path belongs to the team" {
	git init -q "$TEST_ROOT/empty"
	local check='problem() { echo "PROBLEM $*"; }; source "$1/lib/links.sh"; repo_path_untracked "$2" CLAUDE.local.md'
	run bash -c "$check" _ "$BATS_TEST_DIRNAME/.." "$TEST_ROOT/empty"
	[ "$status" -eq 0 ]
	touch "$TEST_ROOT/empty/CLAUDE.local.md"
	git -C "$TEST_ROOT/empty" add CLAUDE.local.md
	run bash -c "$check" _ "$BATS_TEST_DIRNAME/.." "$TEST_ROOT/empty"
	[ "$status" -eq 1 ]
	# A branch reference that exists but cannot be read still stops the check.
	git -C "$TEST_ROOT/empty" commit -qm first
	echo broken >"$TEST_ROOT/empty/.git/refs/heads/main"
	run bash -c "$check" _ "$BATS_TEST_DIRNAME/.." "$TEST_ROOT/empty"
	[ "$status" -eq 2 ]
}

@test "sync reports the branch of an unchanged selected repo and workspace" {
	"$SYNC" sync demo >/dev/null
	run "$SYNC" sync demo --repo alpha
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha  develop, already up to date"* ]]
	run "$SYNC" sync demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha  develop, already up to date"*"beta   main, already up to date"* ]]
}

@test "sync global keeps its command title" {
	run "$SYNC" sync global --plain
	[[ "$output" == *"sync global  ·"* ]]
}

@test "verbose check repeats missing links on stderr" {
	run bash -c '"$1" check demo -v 2>"$2"' _ "$SYNC" "$TEST_ROOT/errors"
	[ "$status" -eq 1 ]
	[[ "$output" == *"symlink missing"*"[ WARN ]"* ]]
	grep -q 'demo .*docs: symlink missing' "$TEST_ROOT/errors"
}
