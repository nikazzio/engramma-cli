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

@test "log prints the latest report directly in a terminal" {
	run_in_terminal 100 '' 'timeout 6 "$SYNC" log'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Latest details"* && "$output" != *$'\e[?1049h'* ]]
}

@test "log history opens an earlier run and returns to the history list" {
	run_in_terminal 110 '\033[B\033[C\033[B\033[C\033[D\033[D\033' 'timeout 6 "$SYNC" log browse'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Run history"*"check · studio"*"save · studio"*"Previous run"*"Run history"*$'\e[?1049l'* ]]
}

@test "log browse can list stable IDs and log can reopen a legacy run by ID" {
	run "$SYNC" log browse --ids
	[ "$status" -eq 0 ]
	[[ "$output" == *$'2026-04-19-123456\t'*"save · studio"* ]]

	run "$SYNC" log 2026-04-19-123456
	[ "$status" -eq 0 ]
	[[ "$output" == *"Run ID: 2026-04-19-123456"*"Outcome: Completed"* ]]
	[[ "$output" != *"Previous run"* ]]

	run "$SYNC" log 2026-04-19-123456 --verbose
	[ "$status" -eq 0 ]
	[[ "$output" == *"Previous run"* ]]
}

@test "opening a run by ID refuses paths and symlinks" {
	ln -s "$logs/2026-04-19-123456.log" "$logs/linked.log"
	run "$SYNC" log ../2026-04-19-123456
	[ "$status" -eq 2 ]
	[[ "$output" == *"Invalid run ID"* ]]
	run "$SYNC" log linked --verbose
	[ "$status" -eq 1 ]
	[[ "$output" != *"Previous run"* ]]
}

failed_archive_run() {
	local push_remote="$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	if [[ "${1:-}" = separate-push-remote ]]; then
		push_remote="$TEST_ROOT/delivery.git"
		git clone -q --bare "$ENGRAMMA_DIR" "$push_remote"
		git -C "$ENGRAMMA_DIR" remote add delivery "$push_remote"
		git -C "$ENGRAMMA_DIR" config branch.main.pushRemote delivery
	fi
	"$SYNC" note demo alpha "Saved in the sync"
	printf '#!/bin/sh\nexit 1\n' >"$push_remote/hooks/pre-receive"
	chmod +x "$push_remote/hooks/pre-receive"
	run bash -c 'stderr="$1"; shift; exec "$@" 2>"$stderr"' _ "$TEST_ROOT/retry.stderr" "$SYNC" sync demo --repo alpha --json
	[ "$status" -eq 1 ]
	run_id="$("$PYTHON" -c 'import json,sys; print(json.loads(sys.argv[1])["log_id"])' "$output")"
	[ -f "$logs/$run_id.retry" ]
	mv "$push_remote/hooks/pre-receive" "$TEST_ROOT/rejection-hook"
}

@test "history retries a failed sync push without committing a later note" {
	failed_archive_run
	"$SYNC" note demo alpha "Do not send this edit"
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	run_in_terminal 110 '\033[C\033[F\n\033[B\n\033' 'timeout 8 "$SYNC" log browse'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Partially completed"*"Retry push"*"Archive push confirmed"* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$head" ]
	[ ! -e "$logs/$run_id.retry" ]
	grep -q "Do not send this edit" "$NOTES/repo-notes/alpha.md"
}

@test "history refuses to send commits added after the recorded failure" {
	failed_archive_run
	local before
	before="$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)"
	git -C "$ENGRAMMA_DIR" commit --allow-empty -qm "A later commit"
	run_in_terminal 110 '\033[C\033[F\n\033[B\n\033' 'timeout 8 "$SYNC" log browse'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Retry needs attention"*"commits or push destination changed"* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$before" ]
}

@test "save can retry an exact recorded run from the CLI" {
	failed_archive_run
	"$SYNC" note demo alpha "Keep this edit local"
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	run "$SYNC" save --push-only --run "$run_id"
	[ "$status" -eq 0 ]
	[[ "$output" == *"Archive push confirmed"* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$head" ]
	[ ! -e "$logs/$run_id.retry" ]
	grep -q "Keep this edit local" "$NOTES/repo-notes/alpha.md"
	run "$SYNC" save --push-only --run "$run_id"
	[ "$status" -eq 1 ]
	[[ "$output" == *"Retry is no longer available for this run"* ]]
}

@test "recorded retry uses the original push remote and rejects a destination change" {
	failed_archive_run separate-push-remote
	local before head
	before="$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)"
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	[ "$before" != "$head" ]
	[ "$(git -C "$TEST_ROOT/delivery.git" rev-parse HEAD)" = "$before" ]

	git -C "$ENGRAMMA_DIR" config branch.main.pushRemote origin
	run "$SYNC" save --push-only --run "$run_id"
	[ "$status" -eq 1 ]
	[[ "$output" == *"push destination changed"* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$before" ]

	git -C "$ENGRAMMA_DIR" config branch.main.pushRemote delivery
	run "$SYNC" save --push-only --run "$run_id"
	[ "$status" -eq 0 ]
	[[ "$output" == *"Archive push confirmed"* ]]
	[ "$(git -C "$TEST_ROOT/delivery.git" rev-parse HEAD)" = "$head" ]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$before" ]
}

@test "Check retries only the recorded archive push after confirmation and refreshes the report" {
	failed_archive_run
	"$SYNC" note demo alpha "Later note kept local"
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	run_in_terminal 110 '\033[B\033[B\033[B\n/not pushed\n\n\033[B\n\033[D\033[D\033\033' 'timeout 12 "$SYNC" --color never app check'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Send recorded commits"*"Send the commits of run $run_id"*"Archive push confirmed"*"Check results"* ]]
	[[ "${output##*Archive push confirmed}" != *"Send recorded commits"* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$head" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$head" ]
	[ ! -e "$logs/$run_id.retry" ]
	grep -q "Later note kept local" "$NOTES/repo-notes/alpha.md"
}

@test "Check omits a recorded retry after the push destination changes" {
	failed_archive_run separate-push-remote
	git -C "$ENGRAMMA_DIR" config branch.main.pushRemote origin
	run_in_terminal 110 '\033[B\033[B\033[B\n\033[D\033\033' 'timeout 9 "$SYNC" --color never app check'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Check results"* ]]
	[[ "$output" != *"Send recorded commits"* ]]
	[ -f "$logs/$run_id.retry" ]
}

@test "Check opens archive review for unsaved workspace files without saving them" {
	failed_archive_run
	"$SYNC" note demo alpha "Review only"
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	run_in_terminal 110 '\033[B\033[B\033[B\n/uncommitted\na\033[D\033[D\033\033' 'timeout 10 "$SYNC" --color never app check'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Review archive"*"To save · demo"*"Check results"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$head" ]
	[ -f "$logs/$run_id.retry" ]
}
