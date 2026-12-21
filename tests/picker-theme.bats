#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	"$SYNC" sync demo >/dev/null
}

teardown() {
	teardown_sandbox
}

@test "the picker respects the resolved color flag over the light theme" {
	run_in_terminal 100 '\033' 'ENGRAMMA_THEME=light timeout 5 "$SYNC" status --browse --color=never'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Project details"* ]]
	[[ "$output" != *$'\e[38;2;'* && "$output" != *$'\e[7m'* && "$output" != *$'\e[1;36m'* ]]
	[[ "$output" == *$'\e[?25h\e[?1049l'* ]]
}

@test "the light theme colors the picker when enabled" {
	run_in_terminal 100 '\033' 'ENGRAMMA_THEME=light timeout 5 "$SYNC" status --browse --color=always'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[38;2;52;65;158m'"Project details"* ]]
}

@test "check browse opens a filtered diagnosis and returns to the same selection" {
	echo draft >"$WORKSPACE/alpha/new.txt"
	echo draft >"$WORKSPACE/beta/new.txt"
	run_in_terminal 100 'beta\n\033\033' 'timeout 6 "$SYNC" check demo --browse --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Check diagnostics"*"2/4 visible"*"Checkout at check time"*"main · work only on this computer"*"Next step"*"demo/beta status --short"*"Check diagnostics"*"2/4 visible"* ]]
	[[ "$output" == *"2 local"*"2 repos"* ]]
	[[ "$output" == *$'\e[?25h\e[?1049l'* ]]
}

@test "check browse colors problems and keeps a clean repository inspectable" {
	unlink "$WORKSPACE/docs"
	run_in_terminal 110 'beta\n\033\033' 'ENGRAMMA_THEME=light timeout 6 "$SYNC" check demo --browse --color=always'
	[ "$status" -eq 1 ]
	[[ "$output" == *$'\e[38;2;164;38;62m'*"To fix"* ]]
	[[ "$output" == *$'\e[38;2;35;100;48m'*"Repository · demo/beta"* ]]
	[[ "$output" == *"Checkout at check time"*"No diagnostics for this repository."* ]]
}

@test "check browse rejects redirected output and JSON" {
	run "$SYNC" check demo --browse
	[ "$status" -eq 2 ]
	[[ "$output" == *"--browse requires an interactive terminal"* ]]

	run "$SYNC" check demo --browse --json
	[ "$status" -eq 2 ]
	[[ "$output" == *"--browse cannot be combined with --json"* ]]
}
