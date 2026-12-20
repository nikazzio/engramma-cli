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
	"$SYNC" sync demo >/dev/null
	run_json check demo --json
	[ "$status" -eq 0 ]
	[ "$(json 'd["format"], d["version"], d["ok"], d["exit_status"], d["problems"]')" = "('engramma.check', 1, True, 0, 0)" ]
	[ "$(json 'sorted({r["repo"] for r in d["repos"]})')" = "['alpha', 'beta']" ]
	[ "$(json 'all(r["status"] == "fine" for r in d["repos"])')" = True ]
	[ "$(json 'any(r["status"] == "fine" for r in d["results"])')" = True ]
	[[ "$output" != *$'\e'* ]]
}

@test "check --json reports problems and local work with the exit status" {
	"$SYNC" sync demo >/dev/null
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

	"$SYNC" sync demo >/dev/null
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
	run_json sync demo --json
	[ "$status" -eq 2 ]
	[ -z "$output" ]
	grep -q -- "--json only works with check, list and search" "$TEST_ROOT/stderr"

	run_json check --json --help
	[ "$status" -eq 0 ]
	[[ "$output" == *"Usage: eng check"*"--json"* ]]
}

@test "check --json reports context health warnings with suggestions" {
	"$SYNC" sync demo >/dev/null
	python3 -c 'import pathlib, sys; pathlib.Path(sys.argv[1]).write_text("\n".join(f"- line {i}" for i in range(205)) + "\n")' \
		"$NOTES/memory/alpha/MEMORY.md"
	printf '# Alpha\n@docs/missing.md\n' >"$WORKSPACE/alpha/AGENTS.md"
	"$SYNC" sync demo >/dev/null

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
	"$SYNC" sync demo >/dev/null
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
