#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
}

teardown() {
	teardown_sandbox
}

@test "notes, local diff and review checkpoints use the named workspace" {
	"$SYNC" changes demo
	"$SYNC" note demo "Daily note"
	"$SYNC" note demo alpha "Repository note"
	run "$SYNC" diff demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"Save     workspaces/demo/docs/notes.md"* && "$output" == *"Save     workspaces/demo/repo-notes/alpha.md"* ]]
	"$SYNC" save demo
	run "$SYNC" changes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *docs/notes.md* && "$output" == *repo-notes/alpha.md* ]]
	run "$SYNC" changes demo
	[ "$status" -eq 0 ]
	[ -z "$output" ]
	run "$SYNC" note demo ../outside hello
	[ "$status" -eq 2 ]
}

@test "push-only sends the archive branch without saving a later note or pushing other branches" {
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin main
	git -C "$ENGRAMMA_DIR" switch -qc another
	git -C "$ENGRAMMA_DIR" push -qu origin another
	git -C "$ENGRAMMA_DIR" commit --allow-empty -qm "Only on another"
	git -C "$ENGRAMMA_DIR" switch -q main
	git -C "$ENGRAMMA_DIR" config push.default matching
	"$SYNC" note demo alpha "Already saved"
	git -C "$ENGRAMMA_DIR" add -A
	git -C "$ENGRAMMA_DIR" commit -qm "Save first note"
	"$SYNC" note demo alpha "Keep pending"
	local head other
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	other="$(git -C "$TEST_ROOT/archive.git" rev-parse another)"

	run "$SYNC" save --push-only
	[ "$status" -eq 0 ]
	[[ "$output" == *"Archive push confirmed"* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse main)" = "$head" ]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse another)" = "$other" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$head" ]
	[ -z "$(git -C "$ENGRAMMA_DIR" diff --cached --name-only)" ]
	grep -q "Keep pending" "$NOTES/repo-notes/alpha.md"
	run git -C "$ENGRAMMA_DIR" show HEAD:workspaces/demo/repo-notes/alpha.md
	[[ "$output" != *"Keep pending"* ]]
}

@test "save scans only the selected commit and accepts an exact reviewed blob" {
	local original
	original="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	printf '%s%s\n' '-----BEGIN ' 'PRIVATE KEY-----' >"$NOTES/docs/key.md"
	run "$SYNC" save demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"Possible secret"* && "$output" != *"PRIVATE KEY"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$original" ]
	ENGRAMMA_ALLOW_SECRET_BLOB="$(git hash-object "$NOTES/docs/key.md")" "$SYNC" save demo
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" != "$original" ]
}

@test "conflicts compares a detached document, preserves both originals after choosing the computer version" {
	git clone --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	"$SYNC" sync --yes demo >/dev/null
	rm "$WORKSPACE/docs"
	mkdir "$WORKSPACE/docs"
	echo local >"$WORKSPACE/docs/guide.md"
	exec {editor}>>"$NOTES/docs/guide.md"
	run_in_terminal 90 'c\n' '"$SYNC" conflicts demo'
	[ "$(cat "$WORKSPACE/docs/guide.md")" = local ]
	[ "$(cat "$NOTES/docs/guide.md")" = local ]
	[[ "$output" == *'Original copies saved'* ]]
	local saved
	saved="$(find "$XDG_STATE_HOME/engramma/backup" -name archive -type f)"
	[ "$(cat "$saved")" = guide ]
	echo late-edit >&"$editor"
	exec {editor}>&-
	grep -qx late-edit "${saved%/*}/displaced"
	[ "$(cat "$NOTES/docs/guide.md")" = local ]
}

@test "JSON check carries the suggestion attached to its original diagnostic" {
	env -u ENGRAMMA_DIR -u ENGRAMMA_DATA_DIR "$SYNC" check --json >"$TEST_ROOT/report" 2>/dev/null || [ "$?" = 1 ]
	python3 -c 'import json,sys; rows=json.load(open(sys.argv[1]))["results"]; assert any(r["suggestion"] and "init" in r["suggestion"] for r in rows)' "$TEST_ROOT/report"
}

@test "save runs a custom commit-msg hook with its original helpers and message argument" {
	local hooks="$ENGRAMMA_DIR/local hooks"
	mkdir -p "$hooks/helpers"
	git -C "$ENGRAMMA_DIR" config core.hooksPath 'local hooks'
	echo 'Reviewed locally' >"$hooks/helpers/trailer"
	cat >"$hooks/commit-msg" <<'HOOK'
#!/bin/sh
cat "$(dirname "$0")/helpers/trailer" >>"$1"
HOOK
	chmod +x "$hooks/commit-msg"
	echo change >>"$NOTES/docs/guide.md"
	"$SYNC" save demo
	git -C "$ENGRAMMA_DIR" log -1 --format=%B | grep -qx 'Reviewed locally'
}

@test "an empty diff explains the result and uses terminal colors" {
	git clone --quiet --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin main
	run_in_terminal 100 '' '"$SYNC" diff demo'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Preview only. Remote status is based on the last fetch."* ]]
	[[ "$output" == *$'\e['*"Archive preview"*"No workspace files to save."*"No archive commits to send or receive"* ]]
	run "$SYNC" diff demo
	[[ "$output" != *$'\e'* ]]
}

@test "setup reports unsaved archive changes in preview and after applying" {
	unset ENGRAMMA_VERBOSE
	echo local >>"$NOTES/docs/guide.md"
	run "$SYNC" setup --non-interactive --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"demo: 1 file to save"*"eng save demo"* ]]
	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[[ "$output" == *"eng save demo"*"done with warnings"* ]]
	[ -n "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
}

@test "interrupting archive push returns 130 and keeps the local commit" {
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	echo pending >>"$NOTES/docs/guide.md"
	export TEST_ROOT
	mkdir -p "$TEST_ROOT/slow"
	cat >"$TEST_ROOT/slow/git" <<'GIT'
#!/bin/sh
case " $* " in
	*" push "*) touch "$TEST_ROOT/pushing"; sleep 15 ;;
esac
exec /usr/bin/git "$@"
GIT
	chmod +x "$TEST_ROOT/slow/git"
	export PATH="$TEST_ROOT/slow:$PATH"
	run_in_terminal 100 "" '(for i in $(seq 100); do if [ -e "$TEST_ROOT/pushing" ]; then kill -INT "$(cat "$TEST_ROOT/eng.pid")"; break; fi; sleep 0.1; done) & sh -c "echo \$\$ >\"$TEST_ROOT/eng.pid\"; exec env --default-signal=INT \"$SYNC\" sync --yes demo"; echo "exit $?"'
	[[ "$output" == *"exit 130"* ]]
	[[ "$output" == *"Archive context committed on this computer"*"Archive push outcome unknown"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-list --count '@{upstream}..HEAD')" -eq 1 ]
	git -C "$ENGRAMMA_DIR" show HEAD:workspaces/demo/docs/guide.md | grep -q pending
	refute pgrep -f "$TEST_ROOT/slow/git" >/dev/null
}

@test "note accepts literal status flags after the option delimiter" {
	"$SYNC" note demo -- --short
	grep -Fxq -- --short "$NOTES/docs/notes.md"
}
