#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
}

teardown() {
	teardown_sandbox
}

# Refuse just the rename that publishes a prepared copy.
fail_publish() {
	export FAILED_DESTINATION="$1"
	mkdir -p "$TEST_ROOT/bin"
	# Native replacement uses renameat2 instead of spawning mv or ln.
	if [[ -n "$ENG_TEST_BINARY" && -f "$1" && ! -L "$1" ]]; then
		chmod a-w "$1"
		return
	fi
	if [[ -n "$ENG_TEST_BINARY" && -L "$1" ]]; then
		printf '#!/bin/sh\nexit 1\n' >"$TEST_ROOT/bin/cp"
		chmod +x "$TEST_ROOT/bin/cp"
		export PATH="$TEST_ROOT/bin:$PATH"
		return
	fi
	# The publication fails: a rename or, over an existing file, the final link.
	# Putting a displaced original back is still allowed.
	cat >"$TEST_ROOT/bin/mv" <<'EOF'
#!/usr/bin/env bash
[[ "${!#}" != "$FAILED_DESTINATION" || "${*: -2:1}" == */.engramma-displaced-*/original ]] || exit 1
exec /bin/mv "$@"
EOF
	cat >"$TEST_ROOT/bin/ln" <<'EOF'
#!/usr/bin/env bash
[[ " $* " == *" -s"* || "${!#}" != "$FAILED_DESTINATION" ]] || exit 1
exec /bin/ln "$@"
EOF
	chmod +x "$TEST_ROOT/bin/mv" "$TEST_ROOT/bin/ln"
	export PATH="$TEST_ROOT/bin:$PATH"
}

@test "failed detach of a directory restores the original link and reports failure" {
	mkdir -p "$WORKSPACE"
	ln -s "$NOTES/docs" "$WORKSPACE/docs"
	fail_publish "$WORKSPACE/docs"
	run "$SYNC" detach demo
	[ "$status" -eq 1 ]
	[ "$(readlink "$WORKSPACE/docs")" = "$NOTES/docs" ]
	[ "$(cat "$WORKSPACE/docs/guide.md")" = guide ]
}

@test "failed detach of a repo note keeps its import and reports failure" {
	git clone -q "$(remote_path alpha)" "$WORKSPACE/alpha"
	echo "@$NOTES/repo-notes/alpha.md" >"$WORKSPACE/alpha/CLAUDE.local.md"
	fail_publish "$WORKSPACE/alpha/CLAUDE.local.md"
	run "$SYNC" detach demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"note copy failed"* ]]
	[ "$(cat "$WORKSPACE/alpha/CLAUDE.local.md")" = "@$NOTES/repo-notes/alpha.md" ]
}

@test "detach preserves a tracked import and a staged personal symlink" {
	local repo="$WORKSPACE/alpha"
	mkdir -p "$NOTES/repo-files/alpha"
	echo demo >"$NOTES/repo-files/alpha/local.txt"
	"$SYNC" sync demo >/dev/null
	git -C "$repo" add -f CLAUDE.local.md
	git -C "$repo" commit -qm "track import"
	git -C "$repo" rm -q --cached CLAUDE.local.md
	git -C "$repo" add -f local.txt
	run "$SYNC" detach demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot detach a team file"* ]]
	[ "$(cat "$repo/CLAUDE.local.md")" = "@$NOTES/repo-notes/alpha.md" ]
	[ "$(readlink "$repo/local.txt")" = "$NOTES/repo-files/alpha/local.txt" ]
}

@test "sync does not recreate team files or skill directories staged for deletion" {
	local repo="$WORKSPACE/alpha"
	git clone -q -b develop "$(remote_path alpha)" "$repo"
	mkdir -p "$repo/.agents/skills/demo" "$NOTES/skills/alpha/demo" "$NOTES/repo-files/alpha"
	echo team >"$repo/.agents/skills/demo/SKILL.md"
	echo team >"$repo/.worktreeinclude"
	echo team >"$repo/AGENTS.md"
	echo personal >"$NOTES/skills/alpha/demo/SKILL.md"
	echo personal >"$NOTES/repo-files/alpha/AGENTS.md"
	git -C "$repo" add -f .agents .worktreeinclude AGENTS.md
	git -C "$repo" commit -qm "track team files"
	git -C "$repo" rm -qr .agents .worktreeinclude AGENTS.md
	run "$SYNC" sync demo
	[ "$status" -eq 1 ]
	[ ! -e "$repo/AGENTS.md" ]
	[ ! -e "$repo/.worktreeinclude" ]
	[ ! -e "$repo/.agents/skills/demo" ]
}

@test "config and notes retain permissions and preserve the original on publication failure" {
	local config="$XDG_CONFIG_HOME/engramma/config" notes="$NOTES/docs/notes.md"
	mkdir -p "${config%/*}"
	echo 'threads = 3' >"$config"
	echo 'first' >"$notes"
	chmod 640 "$config" "$notes"
	"$SYNC" config set threads 5
	"$SYNC" note demo second
	[ "$(stat -c %a "$config")" = 640 ]
	[ "$(stat -c %a "$notes")" = 640 ]
	[ "$(cat "$notes")" = $'first\n\nsecond' ]
	fail_publish "$notes"
	run "$SYNC" note demo third
	[ "$status" -eq 1 ]
	[ "$(cat "$notes")" = $'first\n\nsecond' ]
	[ -z "$(find "$NOTES/docs" -name 'notes.md.engramma-*')" ]
}

# A Linux write lease pauses the reader after stat and before open completes.
# Release it only after the editor has saved in place or replaced the inode.
concurrent_note_edit() {
	"$PYTHON" - "$SYNC" "$NOTE" "$1" <<'PYTHON'
import fcntl
import signal
import subprocess
import sys
from pathlib import Path

program, filename, mode = sys.argv[1:]
note = Path(filename)
signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGIO})
with note.open("r+") as editor:
    fcntl.fcntl(editor, fcntl.F_SETLEASE, fcntl.F_WRLCK)
    with subprocess.Popen([program, "note", "demo", "second"]) as child:
        try:
            if signal.sigtimedwait({signal.SIGIO}, 5) is None:
                raise TimeoutError("note was never opened")
            if mode == "replace":
                saved = note.with_suffix(".new")
                saved.write_text("editor")
                saved.replace(note)
            else:
                editor.write("editor")
                editor.flush()
        finally:
            fcntl.fcntl(editor, fcntl.F_SETLEASE, fcntl.F_UNLCK)
        sys.exit(child.wait(timeout=5))
PYTHON
}

@test "a concurrent editor wins when adding a note" {
	export NOTE="$NOTES/docs/notes.md"
	echo 'first' >"$NOTE"
	if [[ -n "$ENG_TEST_BINARY" ]]; then
		run concurrent_note_edit in-place
	else
	mkdir -p "$TEST_ROOT/bin"
	cat >"$TEST_ROOT/bin/cat" <<'EOF'
#!/usr/bin/env bash
/bin/cat "$@" || exit 1
if [[ "${!#}" == "$NOTE" ]]; then echo 'editor' >"$NOTE"; fi
EOF
	chmod +x "$TEST_ROOT/bin/cat"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" note demo second
	fi
	[ "$status" -eq 1 ]
	[ "$(cat "$NOTE")" = editor ]
}

@test "failed new workspace leaves no partial folder and can be retried" {
	fail_publish "$ENGRAMMA_DIR/workspaces/fresh"
	run "$SYNC" new fresh clients/fresh
	[ "$status" -eq 1 ]
	[ ! -e "$FAILED_DESTINATION" ]
	[ -z "$(find "$ENGRAMMA_DIR/workspaces" -name '.new-*')" ]
	export FAILED_DESTINATION=""
	run "$SYNC" new fresh clients/fresh
	[ "$status" -eq 0 ]
	[ -f "$ENGRAMMA_DIR/workspaces/fresh/README.md" ]
}

@test "failed addition preserves a repo list without a trailing newline" {
	printf 'seed git@example.com:team/seed.git' >"$NOTES/repos.txt"
	cp "$NOTES/repos.txt" "$TEST_ROOT/before"
	fail_publish "$NOTES/repos.txt"
	run "$SYNC" add demo git@example.com:team/extra.git
	[ "$status" -eq 1 ]
	cmp "$NOTES/repos.txt" "$TEST_ROOT/before"
}

@test "new and add reject destinations that escape their workspace" {
	for location in /elsewhere ../elsewhere team/../../elsewhere 'team folder'; do
		run "$SYNC" new fresh "$location"
		[ "$status" -eq 2 ]
		[ ! -e "$ENGRAMMA_DIR/workspaces/fresh" ]
	done
	run "$SYNC" add ../workspaces/demo git@example.com:team/extra.git
	[ "$status" -eq 2 ]
	mkdir -p "$HOME/workspace" "$TEST_ROOT/elsewhere"
	ln -s "$TEST_ROOT/elsewhere" "$HOME/workspace/outside"
	run "$SYNC" new fresh outside/fresh
	[ "$status" -eq 2 ]
	ln -s "$TEST_ROOT/elsewhere" "$ENGRAMMA_DIR/workspaces/outside"
	run "$SYNC" add outside git@example.com:team/extra.git
	[ "$status" -eq 1 ]
	[ ! -e "$TEST_ROOT/elsewhere/repos.txt" ]
	for url in git@example.com:team/.. git@example.com:team/ git@example.com:team/.; do
		run "$SYNC" add demo "$url"
		[ "$status" -eq 2 ]
	done
}

@test "concurrent additions retain both repositories and reject a duplicate" {
	"$SYNC" add demo git@example.com:team/one.git >"$TEST_ROOT/one.log" &
	local first=$!
	"$SYNC" add demo git@example.com:team/two.git >"$TEST_ROOT/two.log" &
	local second=$!
	wait "$first"
	wait "$second"
	run "$SYNC" add demo git@example.com:team/one.git
	[ "$status" -eq 1 ]
	[ "$(grep -c '^one ' "$NOTES/repos.txt")" -eq 1 ]
	[ "$(grep -c '^two ' "$NOTES/repos.txt")" -eq 1 ]
}

@test "failed workspace path update keeps the saved paths intact" {
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	printf 'demo %s\n' "$WORKSPACE" >"$XDG_CONFIG_HOME/engramma/paths"
	fail_publish "$XDG_CONFIG_HOME/engramma/paths"
	run "$SYNC" sync demo --path "$HOME/new-demo"
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot save"* ]]
	[ "$(cat "$XDG_CONFIG_HOME/engramma/paths")" = "demo $WORKSPACE" ]
	[ ! -e "$HOME/new-demo" ]
}

@test "failed detach all preserves the archive selection and eng command" {
	unset ENGRAMMA_DIR
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	git -C "${NOTES%/workspaces/demo}" init -q
	printf '%s\n' "${NOTES%/workspaces/demo}" >"$XDG_CONFIG_HOME/engramma/archive"
	"$SYNC" setup
	mkdir -p "$WORKSPACE"
	ln -s "$NOTES/docs" "$WORKSPACE/docs"
	fail_publish "$WORKSPACE/docs"
	run "$SYNC" detach all
	[ "$status" -eq 1 ]
	[ -f "$XDG_CONFIG_HOME/engramma/archive" ]
	[ -L "$HOME/.local/bin/eng" ]
	[ -L "$WORKSPACE/docs" ]
}

@test "failed personal file exclusions leave Git clean and can be retried" {
	mkdir -p "$WORKSPACE" "$NOTES/repo-files/alpha"
	echo "local settings" >"$NOTES/repo-files/alpha/personal.toml"
	git clone -q -b develop "$(remote_path alpha)" "$WORKSPACE/alpha"
	local exclude="$WORKSPACE/alpha/.git/info/exclude"
	cp "$exclude" "$TEST_ROOT/exclude-before"
	fail_publish "$exclude"

	run "$SYNC" sync demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot update the Git exclusions"* ]]
	cmp "$exclude" "$TEST_ROOT/exclude-before"
	[ ! -e "$WORKSPACE/alpha/CLAUDE.local.md" ]
	[ ! -e "$WORKSPACE/alpha/personal.toml" ]
	[ -z "$(git -C "$WORKSPACE/alpha" status --porcelain)" ]

	chmod u+w "$FAILED_DESTINATION"
	export FAILED_DESTINATION=""
	run "$SYNC" sync demo
	[ "$status" -eq 0 ]
	[ -L "$WORKSPACE/alpha/personal.toml" ]
	[ -f "$WORKSPACE/alpha/CLAUDE.local.md" ]
	[ -z "$(git -C "$WORKSPACE/alpha" status --porcelain)" ]
}

@test "failed replacement of an identical personal note preserves its text" {
	mkdir -p "$WORKSPACE"
	git clone -q -b develop "$(remote_path alpha)" "$WORKSPACE/alpha"
	local note="$WORKSPACE/alpha/CLAUDE.local.md"
	cp "$NOTES/repo-notes/alpha.md" "$note"
	fail_publish "$note"

	run "$SYNC" sync demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"note write failed"* ]]
	[[ "$output" != *"CLAUDE.local.md updated"* ]]
	cmp "$note" "$NOTES/repo-notes/alpha.md"

	chmod u+w "$FAILED_DESTINATION"
	export FAILED_DESTINATION=""
	run "$SYNC" sync demo
	[ "$status" -eq 0 ]
	[ "$(cat "$note")" = "@$NOTES/repo-notes/alpha.md" ]
}

@test "sync preserves a tracked local note including a staged deletion" {
	cp "$NOTES/repo-notes/alpha.md" "$TEST_ROOT/seeds/alpha/CLAUDE.local.md"
	git -C "$TEST_ROOT/seeds/alpha" switch -q develop
	git -C "$TEST_ROOT/seeds/alpha" add CLAUDE.local.md
	push_to_remote alpha develop "track a team note"
	mkdir -p "$WORKSPACE"
	git clone -q -b develop "$(remote_path alpha)" "$WORKSPACE/alpha"

	run "$SYNC" sync demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"team file"*"personal note skipped"* ]]
	cmp "$WORKSPACE/alpha/CLAUDE.local.md" "$NOTES/repo-notes/alpha.md"
	[ -z "$(git -C "$WORKSPACE/alpha" status --porcelain)" ]

	git -C "$WORKSPACE/alpha" rm -q CLAUDE.local.md
	run "$SYNC" sync demo
	[ "$status" -eq 1 ]
	[ ! -e "$WORKSPACE/alpha/CLAUDE.local.md" ]
	[ "$(git -C "$WORKSPACE/alpha" status --porcelain)" = "D  CLAUDE.local.md" ]
}

@test "an editor saving while a note is published keeps its version" {
	export NOTE="$NOTES/docs/notes.md"
	echo 'first' >"$NOTE"
	if [[ -n "$ENG_TEST_BINARY" ]]; then
		run concurrent_note_edit replace
	else
	mkdir -p "$TEST_ROOT/bin"
	# The editor writes into the file just as engramma renames it aside.
	cat >"$TEST_ROOT/bin/mv" <<'EOF'
#!/usr/bin/env bash
if [[ "${!#}" == */.engramma-displaced-*/original && "${*: -2:1}" == "$NOTE" ]]; then echo 'editor' >"$NOTE"; fi
exec /bin/mv "$@"
EOF
	chmod +x "$TEST_ROOT/bin/mv"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" note demo second
	fi
	[ "$status" -eq 1 ]
	[ "$(cat "$NOTE")" = editor ]
	[ -z "$(find "$NOTES/docs" -name '.engramma-displaced-*')" ]
	[ -z "$(find "$NOTES/docs" -name 'notes.md.engramma-*')" ]
}

@test "settings replacement never moves the live configuration out of the way" {
	"$SYNC" config set threads 4
	export SETTINGS="$XDG_CONFIG_HOME/engramma/config"
	mkdir -p "$TEST_ROOT/bin"
	cat >"$TEST_ROOT/bin/mv" <<'MV'
#!/usr/bin/env bash
if [[ "${*: -2:1}" == "$SETTINGS" ]]; then exit 1; fi
exec /bin/mv "$@"
MV
	chmod +x "$TEST_ROOT/bin/mv"
	PATH="$TEST_ROOT/bin:$PATH" "$SYNC" config set threads 7
	[ "$("$SYNC" config get threads)" = 7 ]
}
