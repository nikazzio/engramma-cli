#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	logs="$XDG_STATE_HOME/engramma/logs"
	mkdir -p "$logs"
	printf 'Engramma · save studio\nPrevious run\nEngramma · save · result 0\n' >"$logs/2026-04-19-123456.log"
	printf 'engramma  check  · local check\nWorkspace scope · studio\nLatest details\n ! done with warnings  · 1s\n' >"$logs/2026-04-19-123457.log"
	touch -t 202604191234.56 "$logs/2026-04-19-123456.log"
	touch -t 202604191234.57 "$logs/2026-04-19-123457.log"
}

teardown() {
	teardown_sandbox
}

@test "log prints the latest saved run to stdout with plain output" {
	run "$SYNC" log --plain
	[ "$status" -eq 0 ]
	[ "$output" = "$(cat "$logs/2026-04-19-123457.log")" ]
}

@test "log opens the latest report and restores the terminal on Escape" {
	run_in_terminal 100 '\e' 'timeout 6 "$SYNC" log'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Latest log"*"check · studio · done with warnings"* ]]
	[[ "$output" == *"Latest details"* ]]
	[[ "$output" == *$'\e[?1049h'*$'\e[?1049l'* ]]
}

@test "log history opens an earlier run and returns to the history list" {
	run_in_terminal 110 '\033[B\033[C\033[D\033' 'timeout 6 "$SYNC" log browse'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Log history"*"check · studio"*"save · studio"*"Previous run"*"Log history"*$'\e[?1049l'* ]]
}
