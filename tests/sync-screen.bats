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
