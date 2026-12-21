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
	[[ "$output" == *"Check diagnostics"*"1/2 visible"*"Next step"*"demo/beta status --short"*"Check diagnostics"*"1/2 visible"* ]]
	[[ "$output" == *$'\e[?25h\e[?1049l'* ]]
}

@test "check browse rejects redirected output and JSON" {
	run "$SYNC" check demo --browse
	[ "$status" -eq 2 ]
	[[ "$output" == *"--browse requires an interactive terminal"* ]]

	run "$SYNC" check demo --browse --json
	[ "$status" -eq 2 ]
	[[ "$output" == *"--browse cannot be combined with --json"* ]]
}
