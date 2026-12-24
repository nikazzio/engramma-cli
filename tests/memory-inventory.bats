#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	mkdir -p "$HOME/.local/bin"
	unset ENGRAMMA_VERBOSE
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add -A
	git -C "$ENGRAMMA_DIR" commit -qm 'Test archive'
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin main
}

teardown() {
	teardown_sandbox
}

@test "inventory counts acquisition, commit and confirmed push and logs a file with spaces" {
	local root
	root="$(memory_dir_for "$WORKSPACE/beta")"
	mkdir -p "$root"
	printf 'Fake private content\n' >"$root/test note.md"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"computer · 1 copied"* ]]
	[[ "$output" == *"save · 1 saved"* && "$output" == *"push · 1 pushed"* ]]
	[[ "$output" != *"test note.md"* ]]
	[ -L "$root" ]

	run "$SYNC" log
	[[ "$output" == *'computer · copied · scope demo/beta · file test\ note.md'* ]]
	[[ "$output" == *'save · saved · scope demo/beta · file test\ note.md'* ]]
	[[ "$output" == *'push · pushed · scope demo/beta · file test\ note.md'* ]]
	[[ "$output" != *"Fake private content"* ]]
	local logfile
	for logfile in "$XDG_STATE_HOME"/engramma/logs/*.log; do
		[ "$(stat -c %a "$logfile")" = 600 ]
	done
}

@test "dry run and failed sync show both conflicting and blocked files without adopting them" {
	local root
	root="$(memory_dir_for "$WORKSPACE/alpha")"
	mkdir -p "$root"
	printf 'local copy\n' >"$root/MEMORY.md"
	printf 'new note\n' >"$root/extra.md"

	run "$SYNC" sync demo -n -v
	[ "$status" -eq 1 ]
	[[ "$output" == *"conflict · scope demo/alpha · file MEMORY.md"* ]]
	[[ "$output" == *"blocked · scope demo/alpha · file extra.md"* ]]
	[ ! -e "$NOTES/memory/alpha/extra.md" ]

	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"1 conflict · 1 blocked"* ]]
	[ ! -L "$root" ]
	[ ! -e "$NOTES/memory/alpha/extra.md" ]

	run "$SYNC" log
	[[ "$output" == *"conflict · scope demo/alpha · file MEMORY.md"* ]]
	[[ "$output" == *"blocked · scope demo/alpha · file extra.md"* ]]
}

@test "a partial local copy records the actual copied file and the file left behind" {
	local root
	root="$(memory_dir_for "$WORKSPACE/beta")"
	mkdir -p "$root"
	printf 'first\n' >"$root/a.md"
	printf 'second\n' >"$root/b.md"
	cat >"$HOME/.local/bin/cp" <<'EOF'
#!/usr/bin/env bash
[[ $* != *' -n -T '* || "${@: -2:1}" != */b.md ]] || exit 9
exec /usr/bin/cp "$@"
EOF
	chmod +x "$HOME/.local/bin/cp"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[ -f "$NOTES/memory/beta/a.md" ]
	[ ! -e "$NOTES/memory/beta/b.md" ]
	[ ! -L "$root" ]
	cmp "$root/a.md" "$NOTES/memory/beta/a.md"
	run "$SYNC" log
	[[ "$output" == *"copied · scope demo/beta · file a.md · link failed"* ]]
	[[ "$output" == *"blocked · scope demo/beta · file b.md"* ]]
}

@test "the remote inventory counts additions and deletions only after fast forward" {
	local other="$TEST_ROOT/other"
	git clone -q "$TEST_ROOT/archive.git" "$other"
	git -C "$other" rm -q workspaces/demo/memory/alpha/MEMORY.md
	mkdir -p "$other/workspaces/demo/memory/beta"
	printf 'received note\n' >"$other/workspaces/demo/memory/beta/note.md"
	git -C "$other" add -A
	git -C "$other" commit -qm 'Replace memory'
	git -C "$other" push -q

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"receive · 2 received"* ]]
	run "$SYNC" log
	[[ "$output" == *"receive · received · scope demo/alpha · file MEMORY.md · deleted"* ]]
	[[ "$output" == *"receive · received · scope demo/beta · file note.md · added"* ]]
}

@test "save keeps its own log and distinguishes a failed push from a successful retry" {
	printf 'local change\n' >>"$NOTES/memory/alpha/MEMORY.md"
	printf '#!/bin/sh\nexit 1\n' >"$TEST_ROOT/archive.git/hooks/pre-receive"
	chmod +x "$TEST_ROOT/archive.git/hooks/pre-receive"

	run "$SYNC" save demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"save · 1 saved"* && "$output" == *"push · 1 push to retry"* ]]
	run "$SYNC" log
	[[ "$output" == *"save · saved · scope demo/alpha · file MEMORY.md"* ]]
	[[ "$output" == *"archive push failed"* && "$output" == *"push · push to retry · scope demo/alpha"* ]]
	[[ "$output" != *"push · pushed"* ]]

	printf '#!/bin/sh\nexit 0\n' >"$TEST_ROOT/archive.git/hooks/pre-receive"
	run "$SYNC" save demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"push · 1 pushed"* && "$output" != *"save · 1 saved"* ]]
	run "$SYNC" log
	[[ "$output" == *"push · pushed · scope demo/alpha · file MEMORY.md"* ]]
}

@test "disabled memory and unknown scopes show the reasons for each exclusion" {
	"$SYNC" setup --yes --agents none >/dev/null
	mkdir -p "$NOTES/memory/outside-archive"
	printf 'unlinked note\n' >"$NOTES/memory/outside-archive/old.md"

	run "$SYNC" sync demo -n -v
	[ "$status" -eq 0 ]
	[[ "$output" == *"computer · excluded · scope demo/alpha · file MEMORY.md · memory sync is off"* ]]
	[[ "$output" == *"computer · excluded · scope demo/outside-archive · file old.md · scope not declared in the workspace"* ]]
	[[ "$output" == *"save · excluded · scope demo/outside-archive · file old.md"* ]]
}

@test "eng log uses the newest write even when the newest filename sorts first" {
	local logs="$XDG_STATE_HOME/engramma/logs"
	mkdir -p "$logs"
	printf 'first run\n' >"$logs/2026-11-28-000000.log"
	printf 'second run\n' >"$logs/2026-11-28-000000-123.log"
	touch -t 202611280000.00 "$logs/2026-11-28-000000.log"
	touch -t 202611280000.01 "$logs/2026-11-28-000000-123.log"

	run "$SYNC" log
	[ "$status" -eq 0 ]
	[ "$output" = "second run" ]
}

@test "unregistered memory is excluded from linking and still included in commit and retry" {
	mkdir -p "$NOTES/memory/old"
	printf 'demo memory\n' >"$NOTES/memory/old/note.md"
	printf '#!/bin/sh\nexit 1\n' >"$TEST_ROOT/archive.git/hooks/pre-receive"
	chmod +x "$TEST_ROOT/archive.git/hooks/pre-receive"

	run "$SYNC" sync --yes demo --verbose
	[ "$status" -eq 1 ]
	[[ "$output" == *"computer · excluded · scope demo/old"* ]]
	[[ "$output" == *"save · saved · scope demo/old · file note.md"*"excluded from local links"* ]]
	[[ "$output" == *"push · push to retry · scope demo/old"* ]]

	printf '#!/bin/sh\nexit 0\n' >"$TEST_ROOT/archive.git/hooks/pre-receive"
	run "$SYNC" save demo
	[ "$status" -eq 0 ]
	run "$SYNC" log
	[[ "$output" == *"push · pushed · scope demo/old · file note.md"*"excluded from local links"* ]]
}
