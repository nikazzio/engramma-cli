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

@test "the guide tutorial runs end to end with local remotes" {
	cd "$BATS_TEST_DIRNAME/.."
	sed -n '/^<!-- demo-start -->$/,/^<!-- demo-end -->$/{ /^<!--/d; /^```/d; p; }' docs/tutorial.md >"$TEST_ROOT/tutorial.bash"
	run bash "$TEST_ROOT/tutorial.bash"
	[ "$status" -eq 0 ]
	[[ "$output" == *"local preview"* ]]
	[[ "$output" == *"push failed"* ]]
	[[ "$output" == *"1 commit already saved, to push to the remote"* ]]
	[[ "$output" == *"pushed: the other computers receive it with eng sync"* ]]
	[[ "${lines[-1]}" == "Demo note" ]]
	if [[ -n "${ENGRAMMA_DEMO_TRANSCRIPT:-}" ]]; then printf '%s\n' "$output" >"$ENGRAMMA_DEMO_TRANSCRIPT"; fi
}
