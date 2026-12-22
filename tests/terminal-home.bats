#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
}

teardown() {
	teardown_sandbox
}

@test "bare eng opens the command menu and Escape restores the terminal" {
	run_in_terminal 110 '\033' 'timeout 6 "$SYNC"'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?1049h'*"Engramma"*"Check this computer"*"Sync a workspace or repository"*"Browse run history"*$'\e[?1049l'* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "bare eng retains check output for plain and redirected runs" {
	run "$SYNC" check
	local check_status="$status"
	[[ "$output" == *"not yet on this computer"* ]]
	run "$SYNC"
	[ "$status" -eq "$check_status" ]
	[[ "$output" == *"not yet on this computer"* ]]
	run_in_terminal 90 '' 'timeout 6 "$SYNC" --plain'
	[ "$status" -eq "$check_status" ]
	[[ "$output" != *$'\e[?1049h'* ]]
}

@test "workspace chooser opens repository scope and checks just that checkout" {
	"$SYNC" sync demo >/dev/null
	run_in_terminal 110 '\033[C\033[B\033[C\033' 'timeout 6 "$SYNC" check --select'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Choose what to check"*"Entire workspace · demo"*"Repository · alpha"*"Check diagnostics"*"1 repo"* ]]
}

@test "an action launched from home returns to the command menu" {
	mkdir -p "$XDG_STATE_HOME/engramma/logs"
	echo "Latest run details" >"$XDG_STATE_HOME/engramma/logs/2026-04-19-123456.log"
	run_in_terminal 110 'Read the latest log\n\033[D\033' 'timeout 6 "$SYNC"'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Engramma"*"Latest log"*"Latest run details"*"Engramma"*$'\e[?1049l'* ]]
}
