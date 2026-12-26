#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
}

teardown() {
	teardown_sandbox
}

# Runs eng with stdout in $output and stderr in $TEST_ROOT/stderr.
run_json() {
	run bash -c 'errors="$1"; shift; "$@" 2>"$errors"' _ "$TEST_ROOT/stderr" "$SYNC" "$@"
}

# Evaluates a Python expression on the JSON document in $output, bound to `d`.
# The expressions are written in this file, never taken from command output.
json() {
	python3 -c 'import json, sys; d = json.loads(sys.argv[1]); print(eval(sys.argv[2]))' "$output" "$1"
}

@test "check --json prints only a versioned document on stdout" {
	"$SYNC" sync --yes demo >/dev/null
	run_json check demo --json
	[ "$status" -eq 0 ]
	[ "$(json 'd["format"], d["version"], d["ok"], d["exit_status"], d["problems"]')" = "('engramma.check', 1, True, 0, 0)" ]
	[ "$(json 'sorted({r["repo"] for r in d["repos"]})')" = "['alpha', 'beta']" ]
	[ "$(json 'all(r["status"] == "fine" for r in d["repos"])')" = True ]
	[ "$(json 'any(r["status"] == "fine" for r in d["results"])')" = True ]
	[[ "$output" != *$'\e'* ]]
}

@test "check --json reports problems and local work with the exit status" {
	"$SYNC" sync --yes demo >/dev/null
	rm "$WORKSPACE/docs"
	echo draft >"$WORKSPACE/alpha/draft.txt"
	run_json check demo --json
	[ "$status" -eq 1 ]
	[ "$(json 'd["ok"], d["exit_status"], d["problems"] > 0')" = "(False, 1, True)" ]
	[ "$(json 'any(r["status"] == "problem" and r["section"] == "demo" for r in d["results"])')" = True ]
	[ "$(json 'any(r["status"] == "local" and r["repo"] == "alpha" for r in d["results"])')" = True ]
}

@test "list --json shows workspaces, repositories and what is cloned" {
	run_json list --json
	[ "$status" -eq 0 ]
	[ "$(json 'd["format"], d["version"], [w["name"] for w in d["workspaces"]]')" = "('engramma.list', 1, ['demo'])" ]
	[ "$(json 'd["workspaces"][0]["present"], [r["cloned"] for r in d["workspaces"][0]["repos"]]')" = "(False, [False, False])" ]

	"$SYNC" sync --yes demo >/dev/null
	run_json list demo --json
	[ "$status" -eq 0 ]
	[ "$(json 'd["workspaces"][0]["present"], [r["directory"] for r in d["workspaces"][0]["repos"]]')" = "(True, ['alpha', 'beta'])" ]
	[ "$(json 'all(r["cloned"] and r["branch"] is None for r in d["workspaces"][0]["repos"])')" = True ]
}

@test "list recognizes a linked worktree in text and JSON and rejects a broken gitfile" {
	mkdir -p "$WORKSPACE/beta"
	git clone -q "$TEST_ROOT/remotes/alpha.git" "$TEST_ROOT/main"
	git -C "$TEST_ROOT/main" worktree add -q --detach "$WORKSPACE/alpha"
	echo "gitdir: missing" >"$WORKSPACE/beta/.git"
	run "$SYNC" list demo --plain
	[[ "$output" == *"* alpha"*". beta"* ]]
	run_json list demo --json
	[ "$(json '[r["cloned"] for r in d["workspaces"][0]["repos"]]')" = '[True, False]' ]
}

@test "--json is refused by other commands and keeps help readable" {
	run_json note demo text --json
	[ "$status" -eq 2 ]
	[ -z "$output" ]
	grep -q -- "--json works with check, diff, list, receive" "$TEST_ROOT/stderr"

	run_json check --json --help
	[ "$status" -eq 0 ]
	[[ "$output" == *"Usage: eng check"*"--json"* ]]
}

@test "sync dry-run JSON reports the scoped clone without creating a checkout" {
	run_json sync demo --repo alpha --dry-run --json
	[ "$status" -eq 0 ]
	[ "$(json 'd["format"], d["version"], d["reference_state"], d["ok"], d["exit_status"]')" = "('engramma.sync-preview', 1, 'local', True, 0)" ]
	[ "$(json '[(w["name"], r["name"], r["checkout_action"]) for w in d["workspaces"] for r in w["repos"]]')" = "[('demo', 'alpha', 'clone')]" ]
	[ ! -e "$WORKSPACE" ]
	[ ! -s "$TEST_ROOT/stderr" ]

	run_json sync --dry-run --json
	[ "$status" -eq 0 ]
	[ "$(json 'd["workspaces"]')" = '[]' ]
}

@test "sync dry-run JSON keeps local work visible and does not change it" {
	"$SYNC" sync --yes demo >/dev/null
	printf 'draft\n' >"$WORKSPACE/alpha/draft.txt"
	run_json sync demo --repo alpha --dry-run --json
	[ "$status" -eq 0 ]
	[ "$(json 'd["workspaces"][0]["repos"][0]["checkout_action"]')" = skip_checkout ]
	[ "$(json 'any(f["repo"] == "alpha" and f["status"] == "local" for f in d["workspaces"][0]["findings"])')" = True ]
	[ "$(cat "$WORKSPACE/alpha/draft.txt")" = draft ]
}

@test "sync dry-run JSON does not expose a clone URL" {
	printf 'alpha https://user:fake-secret@example.invalid/alpha.git\n' >"$NOTES/repos.txt"
	run_json sync demo --repo alpha --dry-run --json
	[ "$status" -eq 0 ]
	[ "$(json 'd["workspaces"][0]["repos"][0]["checkout_action"]')" = clone ]
	[[ "$output" != *fake-secret* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "sync JSON reports a confirmed archive push and the selected checkout" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	"$SYNC" note demo alpha "Saved in this run"
	printf '#!/bin/sh\necho hook-output\n' >"$ENGRAMMA_DIR/.git/hooks/post-commit"
	chmod +x "$ENGRAMMA_DIR/.git/hooks/post-commit"

	run_json sync --yes demo --repo alpha --json
	[ "$status" -eq 0 ]
	[ "$(json 'd["format"], d["version"], d["archive"]["commit_created"], d["archive"]["push"]')" = "('engramma.sync', 1, True, 'confirmed')" ]
	[ "$(json '[(r["name"], r["checkout_outcome"]) for w in d["workspaces"] for r in w["repos"]]')" = "[('alpha', 'cloned')]" ]
	[[ "$output" != *hook-output* ]]
	[ ! -e "$WORKSPACE/beta" ]
}

@test "sync JSON distinguishes a saved commit from a rejected push" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	"$SYNC" note demo alpha "Keep this locally on failure"
	printf '#!/bin/sh\nexit 1\n' >"$TEST_ROOT/archive.git/hooks/pre-receive"
	chmod +x "$TEST_ROOT/archive.git/hooks/pre-receive"

	run_json sync --yes demo --repo alpha --json
	[ "$status" -eq 1 ]
	[ "$(json 'd["ok"], d["archive"]["commit_created"], d["archive"]["push"], d["remaining_repositories"]')" = "(False, True, 'failed', [])" ]
	[ "$(json 'any("push failed" in item for item in d["archive"]["findings"])')" = True ]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-list --count '@{upstream}..HEAD')" -eq 1 ]
}

@test "check --json reports context health warnings with suggestions" {
	"$SYNC" sync --yes demo >/dev/null
	python3 -c 'import pathlib, sys; pathlib.Path(sys.argv[1]).write_text("\n".join(f"- line {i}" for i in range(205)) + "\n")' \
		"$NOTES/memory/alpha/MEMORY.md"
	printf '# Alpha\n@docs/missing.md\n' >"$WORKSPACE/alpha/AGENTS.md"
	"$SYNC" sync --yes demo >/dev/null

	run_json check demo --json
	[ "$status" -eq 0 ]
	[ "$(json 'any(r["status"] == "warning" and "memory/alpha/MEMORY.md" in r["message"] and r["suggestion"] for r in d["results"])')" = True ]
	[ "$(json 'any(r["status"] == "warning" and "docs/missing.md" in r["message"] and r["suggestion"] for r in d["results"])')" = True ]
}

@test "an invalid agent profile leaves JSON stdout empty" {
	local key
	key="$(printf '%s' "$ENGRAMMA_DIR" | sha256sum)"
	mkdir -p "$XDG_CONFIG_HOME/engramma/agent-profiles"
	echo claude >"$XDG_CONFIG_HOME/engramma/agent-profiles/${key%% *}"
	run_json check demo --json
	[ "$status" -eq 1 ]
	[ -z "$output" ]
	grep -q 'invalid agent selection' "$TEST_ROOT/stderr"
}

@test "refresh JSON keeps archive results separate from the problem summary" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	"$SYNC" sync --yes demo >/dev/null
	unlink "$WORKSPACE/docs"
	echo draft >"$WORKSPACE/alpha/draft.txt"
	run_json check demo --refresh --json
	[ "$status" -eq 1 ]
	[ "$(json '[r["status"] for r in d["results"] if r["section"] == "archive"]')" = "['fine']" ]
	[ "$(json 'any(r["section"] == "engramma" for r in d["results"])')" = False ]
	grep -q 'docs: symlink missing' "$TEST_ROOT/stderr"
	run "$SYNC" check demo -v
	[[ "$output" == *"1 to fix · 1 warning"*"[ WARN ]"* ]]
}

@test "check and shared sync JSON omit private installation instructions" {
	mkdir -p "$ENGRAMMA_DIR/shared"
	echo 'example-missing-tool # echo example-private-marker' >"$ENGRAMMA_DIR/shared/requires.txt"
	run_json check shared --local --json
	[[ "$output" == *"example-missing-tool not installed"* && "$output" != *example-private-marker* ]]
	if grep -q example-private-marker "$TEST_ROOT/stderr"; then return 1; fi
	run_json sync shared --dry-run --json
	[[ "$output" == *"example-missing-tool not installed"* && "$output" != *example-private-marker* ]]
	refute grep -q example-private-marker "$TEST_ROOT/stderr"
}

@test "workspace names matching computer sections keep their own sync suggestions" {
	for name in configuration program engramma archive; do
		cp -r "$NOTES" "$ENGRAMMA_DIR/workspaces/$name"
		mkdir -p "$HOME/workspace/$name"
		run_json check "$name" --local --json
		[[ "$output" == *"eng sync $name"* && "$output" != *"eng sync shared"* ]]
	done
}
