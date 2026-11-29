#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	export TMPDIR="$TEST_ROOT"
}

teardown() {
	unset TMPDIR
	teardown_sandbox
}

@test "the demo runs end to end with local remotes" {
	run "$BATS_TEST_DIRNAME/../scripts/demo.sh"
	[ "$status" -eq 0 ]
	[[ "$output" == *"anteprima locale"* ]]
	[[ "$output" == *"push fallito"* ]]
	[[ "$output" == *"1 commit già salvati da inviare al remoto"* ]]
	[[ "$output" == *"push fatto: gli altri computer lo ricevono con eng sync"* ]]
	[[ "${lines[-1]}" == "Demo note" ]]
	if [[ -n "${ENGRAMMA_DEMO_TRANSCRIPT:-}" ]]; then printf '%s\n' "$output" >"$ENGRAMMA_DEMO_TRANSCRIPT"; fi
}
