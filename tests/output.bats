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

@test "in a terminal sync leaves its summary after restoring the cursor" {
	run_in_terminal 100 '\033' 'timeout 6 "$SYNC" sync --yes demo'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?25l'*"all in place"*$'\e[?25h'* && "$output" != *$'\e[?1049h'* ]]
}

@test "the repository progress stays within the width of a narrow terminal" {
	"$SYNC" sync --yes demo >/dev/null
	use_slow_fetch 1
	run_in_terminal 40 '\033' 'timeout 8 "$SYNC" sync --yes demo'
	[ "$status" -eq 0 ]
	"$PYTHON" -c '
import re
import sys
import unicodedata

frames = re.sub(r"\x1b\[\d+;1H", "\n", sys.argv[1])
plain = re.sub(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07]*\x07)", "", frames)
rows = [line for line in plain.splitlines() if "0/2 repo" in line]
assert rows, plain
for row in rows:
    width = sum(2 if unicodedata.east_asian_width(char) in {"W", "F"} else 1 for char in row)
    assert width < 40, (width, row)
' "$output"
}

@test "outside a terminal the output has no control codes, even with colors allowed" {
	run env -u NO_COLOR "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" != *$'\e'* ]]
	[[ "$output" == *"all in place"* ]]
}

@test "Ctrl+C stops the zone, gives the cursor back and stops the repo jobs" {
	command -v script >/dev/null || skip "script not installed"
	"$SYNC" sync --yes demo >/dev/null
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
	refute pgrep -f "$TEST_ROOT/slow/git" >/dev/null
}

@test "a question about merged branches stops the zone and is shown with its block" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/one
	git -C "$WORKSPACE/beta" branch issue/two
	git -C "$WORKSPACE/beta" switch --quiet -c feat/local
	git -C "$WORKSPACE/beta" push --quiet -u origin feat/local
	git -C "$WORKSPACE/beta" commit --quiet --allow-empty -m "work never pushed"
	git -C "$WORKSPACE/beta" switch --quiet main
	git -C "$(remote_path beta)" branch --quiet -D feat/local

	run_in_terminal 100 'c\nn\ny\n' 'timeout 6 "$SYNC" sync --yes demo --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"left "*"feat/local"*": commits not on the remote"* ]]
	git -C "$WORKSPACE/beta" rev-parse --verify --quiet refs/heads/feat/local
	[[ "$output" == *"issue/one"*"merged into main"* ]]
	[[ "$output" == *"feat/local"*"removed from the remote"*"commits not on the remote"* ]]
	[[ "$output" == *"Delete these local branches, their commits are on the remote: alpha: issue/one · beta: issue/two?"* ]]
	[[ "$output" == *"alpha: delete the local branches issue/one? [y/N]"*"beta: delete the local branches issue/two? [y/N]"* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/one
	refute git -C "$WORKSPACE/beta" rev-parse --verify --quiet refs/heads/issue/two
}

@test "every run leaves a full log without colors, with the lines hidden without -v" {
	run_in_terminal 100 '\033' 'timeout 6 "$SYNC" sync --yes demo'
	[ "$status" -eq 0 ]
	local log
	log="$(log_files | tail -n 1)"
	grep -q 'localhost.demo.test in the hosts file' "$log"
	grep -q 'all in place' "$log"
	refute grep -q $'\e' "$log"

	run "$SYNC" sync --yes demo
	[[ "$output" != *"localhost.demo.test in the hosts file"* ]]
	grep -q 'localhost.demo.test in the hosts file' "$(log_files | tail -n 1)"
}

@test "Git errors stay on screen and the last 20 logs keep the failure status" {
	mkdir -p "$HOME/.local/state/engramma/logs"
	for day in $(seq -w 1 25); do
		touch "$HOME/.local/state/engramma/logs/2020-01-$day-000000.log"
	done
	echo "broken $TEST_ROOT/remotes/missing.git" >>"$NOTES/repos.txt"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[ "$(log_files | wc -l)" -eq 20 ]
	[[ "$output" == *"fatal"*"missing.git"* ]]
	grep -q "missing.git" "$(log_files | tail -n 1)"
	grep -q "git clone failed (exit 128)" "$(log_files | tail -n 1)"
	refute grep -q "fatal" "$(log_files | tail -n 1)"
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

@test "in a tall terminal the CLI stays inline and the preamble is printed once" {
	run_in_terminal 100 '\033[C\033[D\033' 'stty rows 40; timeout 6 "$SYNC" sync --yes demo'
	[ "$status" -eq 0 ]
	[[ ! "$output" =~ $'\e['[0-9]+";"[0-9]+"r" ]]
	[ "$(grep -o 'WORKSPACE' <<<"$output" | wc -l)" -eq 1 ]
	[ "$(grep -o 'set up this computer' <<<"$output" | wc -l)" -eq 1 ]
	local opening=$'\e[?1049h'
	[[ "$output" != *"$opening"* ]]
	[[ "$output" == *"archive"*"demo"*"alpha"*"all in place"* ]]
}

@test "in a short terminal sync keeps the summary and restores the terminal" {
	run_in_terminal 100 '\033' 'stty rows 14; timeout 6 "$SYNC" sync --yes demo'
	[ "$status" -eq 0 ]
	[[ ! "$output" =~ $'\e['[0-9]+";"[0-9]+"r" ]]
	[[ "$output" == *"all in place"* && "$output" != *$'\e[?1049h'* ]]
}

@test "compact check puts the outcome before the diagnostics" {
	"$SYNC" sync --yes demo >/dev/null
	echo new >"$WORKSPACE/alpha/new.txt"

	run "$SYNC" check
	body="${output%%────*}"
	[[ "$body" == *"Checked this computer · 1 workspace · 2 repositories"* ]]
	[[ "$body" != *"THIS COMPUTER"* && "$body" != *"WORKSPACE"* ]]
	[[ "$body" != *"1 uncommitted file"* ]]
	[[ "$output" == *"demo/alpha"*"1 uncommitted file"* ]]
}

@test "a named workspace shows local changes once under the repository" {
	"$SYNC" sync --yes demo >/dev/null
	echo new >"$WORKSPACE/alpha/new.txt"

	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	[[ "${output%%────*}" != *"1 uncommitted file"* ]]
	[[ "$output" == *"demo/alpha"*"1 uncommitted file"* ]]
	[ "$(grep -c '1 uncommitted file' <<<"$output")" -eq 1 ]
}

@test "compact check groups identical diagnoses and keeps a next step" {
	"$SYNC" sync --yes demo >/dev/null
	echo draft >"$WORKSPACE/alpha/new.txt"
	echo draft >"$WORKSPACE/beta/new.txt"

	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"demo/alpha · demo/beta"*"1 uncommitted file"*"Example for demo/alpha"*"status --short"* ]]
	[ "$(grep -c '1 uncommitted file' <<<"$output")" -eq 1 ]
}

@test "the command that fixes a problem is shown under it in the summary" {
	mkdir -p "$TEST_ROOT/bin" "$HOME/.codex"
	printf '#!/bin/sh\nexit 0\n' >"$TEST_ROOT/bin/codex"
	chmod +x "$TEST_ROOT/bin/codex"
	mkdir -p "$ENGRAMMA_DIR/shared/codex"
	echo codex >"$ENGRAMMA_DIR/shared/requires.txt"
	echo 'skill absent  # install-the-skill' >"$ENGRAMMA_DIR/shared/codex/plugins.txt"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[[ "$output" == *"skill absent missing in Codex"$'\n'*"> install-the-skill"* ]]
	[[ "$output" == *" to fix"* ]]
	[[ "$output" != *"eng sync --yes fixes the automatic ones"* ]]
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
	[[ "$output" != *"✚"* && "$output" != *$'\xef\x81\xa7'* ]]
	run env ENGRAMMA_ICONS=unicode "$SYNC" check
	[[ "$output" == *"✚"* ]]
	run env ENGRAMMA_ICONS=nerd "$SYNC" check
	[[ "$output" == *$'\xef\x81\xa7'* ]]
}

@test "the configuration file picks the icon set and an unknown name falls back" {
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	printf 'icons = "unicode"\n' >"$XDG_CONFIG_HOME/engramma/config.toml"
	run "$SYNC" check
	[[ "$output" == *"✚"* ]]
	printf 'icons = "emoji"\n' >"$XDG_CONFIG_HOME/engramma/config.toml"
	run "$SYNC" check
	[[ "$output" != *"✚"* ]]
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
	"$SYNC" sync --yes demo >/dev/null
	run "$SYNC" check demo
	[[ "$output" != *"log: ~"* ]]
}

@test "plain disables control codes in a terminal" {
	run_in_terminal 90 "" '"$SYNC" sync demo --plain --yes --non-interactive'
	[ "$status" -eq 0 ]
	[[ "$output" != *$'\e'* ]]
	[[ "$output" == *"all in place"* ]]
}

@test "warnings are visible and do not report an all-clear" {
	"$SYNC" sync --yes demo >/dev/null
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
	"$SYNC" setup --yes --agents claude --claude-memory off >/dev/null
	run "$SYNC" check
	[[ "$output" == *"v$(cat "$BATS_TEST_DIRNAME/../VERSION") · agents claude · Claude memory sync off · session start off (hook off)"* ]]

	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	echo '{"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": "[ ! -x ~/.local/bin/engramma ] || ~/.local/bin/engramma session-start"}]}]}}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	run "$SYNC" check
	[[ "$output" == *"· session start off (hook on)"* ]]

	"$SYNC" setup --yes --agents codex >/dev/null
	run "$SYNC" check
	[[ "$output" == *"· agents codex"* && "$output" != *"Claude memory sync"* ]]
}

@test "compact sync counts unchanged repositories and verbose sync lists them" {
	"$SYNC" sync --yes demo >/dev/null
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"2 repositories already up to date"* ]]
	[[ "$output" != *"alpha  develop, already up to date"* ]]

	run "$SYNC" sync --yes demo -v
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha"*"develop, already up to date"*"beta"*"main, already up to date"* ]]
}

@test "live sync shows concurrent fetches before marking repositories complete" {
	"$SYNC" sync --yes demo >/dev/null
	use_slow_fetch 2
	run_in_terminal 110 '\033' 'timeout 8 "$SYNC" sync --yes demo'
	[ "$status" -eq 0 ]
	[[ "$output" == *"0/2 repo"*"fetch 2"* ]]
	[[ "$output" =~ Longest\ active:\ fetch\ (alpha|beta).*1s ]]
	run "$SYNC" log
	[[ "$output" == *"demo/alpha · fetch · done"* ]]
	[[ "$output" == *"demo/beta · fetch · done"* ]]
	[[ "$output" == *"Sync elapsed"* ]]
}

@test "the summary lists what changed and groups the messages by kind, each place on its own line" {
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"changed ("*")"*"demo/alpha"*"demo/beta"* ]]

	echo change >"$WORKSPACE/alpha/new.txt"
	run "$SYNC" check
	[[ "$output" != *"changed ("* ]]
	[[ "$output" == *"only on this computer ("*$'\n'"   demo/alpha"$'\n'"     1 uncommitted file"* ]]
}

@test "sync reports the branch of an unchanged selected repo" {
	"$SYNC" sync --yes demo >/dev/null
	run "$SYNC" sync --yes demo --repo alpha
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha  develop, already up to date"* ]]
}

@test "sync shared names its part of the work" {
	run "$SYNC" sync --yes shared --plain
	[[ "$output" == *"SHARED SETTINGS"* && "$output" != *"WORKSPACE"* ]]
}

@test "verbose check repeats missing links on stderr" {
	run bash -c '"$1" check demo -v 2>"$2"' _ "$SYNC" "$TEST_ROOT/errors"
	[ "$status" -eq 1 ]
	[[ "$output" == *"symlink missing"*"[ WARN ]"* ]]
	grep -q 'demo .*docs: symlink missing' "$TEST_ROOT/errors"
}
