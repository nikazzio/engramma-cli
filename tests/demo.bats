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
	[[ "$output" == *"local preview"* ]]
	[[ "$output" == *"push failed"* ]]
	[[ "$output" == *"1 commit already saved, to push to the remote"* ]]
	[[ "$output" == *"pushed: the other computers receive it with eng sync"* ]]
	[[ "${lines[-1]}" == "Demo note" ]]
	if [[ -n "${ENGRAMMA_DEMO_TRANSCRIPT:-}" ]]; then printf '%s\n' "$output" >"$ENGRAMMA_DEMO_TRANSCRIPT"; fi
}
