#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
}

teardown() {
	teardown_sandbox
}

@test "workspace dry run defaults to a terminal screen and leaves the checkout untouched" {
	run_in_terminal 110 '\033[C\033[D\033' 'timeout 6 "$SYNC" sync demo --dry-run'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?1049h'*"Sync preview"*"Clone · demo/alpha"*$'\e[?1049l'*"dry run finished"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "workspace sync shows its results and leaves a summary outside the screen" {
	run_in_terminal 110 '\033' 'timeout 6 "$SYNC" sync demo'
	[ "$status" -eq 0 ]
	local opening=$'\e[?1049h'
	[[ "$output" == *"$opening"*"Sync results"*"2 changed"*"Archive delivery"*$'\e[?1049l'*"all in place"* ]]
	[[ "${output#*"$opening"}" != *"$opening"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ -d "$WORKSPACE/beta/.git" ]
}

@test "workspace sync restores the terminal for a prune prompt and honors decline" {
	"$SYNC" sync demo >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/finished

	run_in_terminal 110 'n\n\033' 'timeout 6 "$SYNC" sync demo'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?1049l'*"Delete these local branches"*$'\e[?1049h'*"Sync results"* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/finished
}

@test "sync selection requires a terminal and can be canceled before making changes" {
	run "$SYNC" sync --select
	[ "$status" -eq 2 ]
	[[ "$output" == *"--select requires an interactive terminal"* ]]

	run_in_terminal 110 '\033' 'timeout 6 "$SYNC" sync --select'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Select what to sync"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "plain terminal dry run uses the static report" {
	run_in_terminal 110 '' 'timeout 6 "$SYNC" sync demo --dry-run --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"dry run finished"* ]]
	[[ "$output" != *$'\e[?1049h'* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "non-interactive terminal sync uses static progress and report" {
	run_in_terminal 110 '' 'timeout 6 "$SYNC" sync demo --non-interactive'
	[ "$status" -eq 0 ]
	[[ "$output" == *"all in place"* ]]
	[[ "$output" != *$'\e[?1049h'* && "$output" != *$'\e[?25l'* ]]
}

@test "confirming a single repository in sync selection leaves its siblings untouched" {
	run_in_terminal 110 '\033[C\033[B\033[C\033[B\n\033' 'timeout 8 "$SYNC" sync --select'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Select what to sync"*"Apply sync to demo/alpha"*"Sync results"*"1 changed"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ ! -e "$WORKSPACE/beta" ]
}

@test "canceling sync at the confirmation leaves the workspace untouched" {
	run_in_terminal 110 '\033[C\033[B\033[C\033' 'timeout 6 "$SYNC" sync --select'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Review sync selection"*"Apply sync to demo/alpha"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "an implicit terminal report falls back without a controlling terminal" {
	run_in_terminal 110 '' 'timeout 6 setsid --wait "$SYNC" sync demo --dry-run'
	[ "$status" -eq 0 ]
	[[ "$output" == *"dry run finished"* && "$output" != *$'\e[?1049h'* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "sync report counts deleted branches separately from checkout changes" {
	"$SYNC" sync demo >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/finished
	run_in_terminal 120 '\033[C\033[C\033[D\033[D\033' 'timeout 6 "$SYNC" sync demo --prune'
	[ "$status" -eq 0 ]
	[[ "$output" == *"0 changed repos"*"1 local branch deleted"* ]]
	[[ "$output" == *"alpha: local branch issue/finished deleted"* ]]
	! git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/finished
}

@test "Ctrl+C in the completed sync report closes it without changing the saved outcome" {
	export TEST_ROOT
	run env -u CI -u NO_COLOR TERM=xterm-256color bash -c '
		{ for ((i=0; i<100; i++)); do
			if test -f "$TEST_ROOT/sync-terminal" && grep -q "visible" "$TEST_ROOT/sync-terminal"; then
				printf "\003"
				break
			fi
			sleep 0.05
		done; } | timeout 8 script -qefc "\"$SYNC\" sync demo" "$TEST_ROOT/sync-terminal"
	'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?1049l'*"all in place"* ]]
	run "$SYNC" log
	[[ "$output" == *"all in place"* && "$output" != *"result 130"* ]]
}

@test "an external SIGINT after sync completes preserves the operation outcome" {
	export TEST_ROOT
	run env -u CI -u NO_COLOR TERM=xterm-256color bash -c '
		{ for ((i=0; i<100; i++)); do
			if test -f "$TEST_ROOT/sync-terminal" && grep -q "visible" "$TEST_ROOT/sync-terminal"; then
				kill -INT "$(cat "$TEST_ROOT/eng.pid")"
				break
			fi
			sleep 0.05
		done; } | timeout 8 script -qefc '"'"'echo $$ >"$TEST_ROOT/eng.pid"; exec env --default-signal=INT "$SYNC" sync demo'"'"' "$TEST_ROOT/sync-terminal"
	'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?1049l'*"all in place"* ]]
	run "$SYNC" log
	[[ "$output" == *"all in place"* && "$output" != *"result 130"* ]]
}
