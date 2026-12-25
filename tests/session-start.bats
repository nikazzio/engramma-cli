#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	mkdir -p "$HOME/.local/bin"
	printf '#!/bin/sh\nexit 0\n' >"$HOME/.local/bin/claude"
	chmod +x "$HOME/.local/bin/claude"
	SHARED="$ENGRAMMA_DIR/shared"
	SETTINGS="$ENGRAMMA_CLAUDE_HOME/settings.json"
	HOOK='[ ! -x ~/.local/bin/engramma ] || ~/.local/bin/engramma session-start'
	mkdir -p "$SHARED/claude"
	echo 'claude/settings.json  ${CLAUDE_HOME}/settings.json  merge' >"$SHARED/links.txt"
	echo '{"theme": "dark", "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "notify.sh"}]}]}}' >"$SHARED/claude/settings.json"
	git -C "$ENGRAMMA_DIR" init --quiet
	git -C "$ENGRAMMA_DIR" add -A
	git -C "$ENGRAMMA_DIR" commit --quiet -m "archive"
	git clone --quiet --bare "$ENGRAMMA_DIR" "$(remote_path archive)"
	git -C "$ENGRAMMA_DIR" remote add origin "$(remote_path archive)"
	git -C "$ENGRAMMA_DIR" push --quiet -u origin main
}

teardown() {
	teardown_sandbox
}

# The commands of the session-start hooks in a settings file, one per line.
session_hooks() {
	"$PYTHON" -c '
import json, re, sys
settings = json.load(open(sys.argv[1]))
for groups in settings.get("hooks", {}).values():
    for group in groups:
        for hook in group["hooks"]:
            if re.search(r"\b(engramma|eng) session-start\b", hook.get("command", "")):
                print(hook["command"])
' "$1"
}

# A commit pushed to the archive remote by another computer.
push_from_other_computer() {
	local other="$TEST_ROOT/other"
	[[ -d "$other" ]] || git clone --quiet "$(remote_path archive)" "$other"
	echo "$1" >>"$other/workspaces/demo/docs/guide.md"
	git -C "$other" commit --quiet -am "$1"
	git -C "$other" push --quiet
}

@test "a new computer has no hook until it chooses one" {
	run "$SYNC" setup --agents claude --non-interactive
	[ "$status" -eq 0 ]
	[ -z "$(session_hooks "$SETTINGS")" ]
	[[ "$output" == *"session_start = manual: no hook"* ]]
	run "$SYNC" config get session_start
	[ "$output" = manual ]
}

@test "config set adds the hook to settings without any hook" {
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	echo '{"theme": "dark"}' >"$SETTINGS"
	run "$SYNC" config set session_start check
	[ "$status" -eq 0 ]
	[ "$(session_hooks "$SETTINGS")" = "$HOOK" ]
	[ "$(json_value "$SETTINGS" '["theme"]')" = '"dark"' ]
}

@test "config set adds and removes only the hook of engramma" {
	"$SYNC" setup --agents claude --non-interactive >/dev/null
	run "$SYNC" config set session_start check
	[ "$status" -eq 0 ]
	[[ "$output" == *"session-start hook added to ~/.claude/settings.json"* ]]
	[ "$(session_hooks "$SETTINGS")" = "$HOOK" ]
	grep -q notify.sh "$SETTINGS"

	run "$SYNC" config set session_start update
	[ "$status" -eq 0 ]
	[[ "$output" != *"hook added"* ]]
	[ "$(session_hooks "$SETTINGS")" = "$HOOK" ]

	run "$SYNC" config set session_start off
	[ "$status" -eq 0 ]
	[[ "$output" == *"session-start hook removed from ~/.claude/settings.json"* ]]
	[ -z "$(session_hooks "$SETTINGS")" ]
	grep -q notify.sh "$SETTINGS"
	[ "$(json_value "$SETTINGS" '["theme"]')" = '"dark"' ]
}

@test "unset goes back to manual and leaves the hook where it is" {
	"$SYNC" setup --agents claude --session-start update --non-interactive >/dev/null
	run "$SYNC" config unset session_start
	[ "$status" -eq 0 ]
	[[ "$output" == *"engramma no longer manages the session-start hook"* ]]
	[ "$(session_hooks "$SETTINGS")" = "$HOOK" ]
	run "$SYNC" check
	[[ "$output" == *"session_start = manual: hook added outside engramma"* ]]
}

@test "setup --session-start saves the choice and adds the hook, the preview changes nothing" {
	run "$SYNC" setup --agents claude --session-start check --non-interactive --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"would set session_start = check"* ]]
	[[ "$output" == *"would add the session-start hook"* ]]
	[ ! -e "$SETTINGS" ] || [ -z "$(session_hooks "$SETTINGS")" ]
	[ "$("$SYNC" config get session_start)" = manual ]

	run "$SYNC" setup --agents claude --session-start check --non-interactive
	[ "$status" -eq 0 ]
	[[ "$output" == *"session_start = check in"* ]]
	[[ "$output" == *"added the session-start hook"* ]]
	[ "$("$SYNC" config get session_start)" = check ]
	[ "$(session_hooks "$SETTINGS")" = "$HOOK" ]

	run "$SYNC" check
	[ "$status" -eq 0 ]
	[[ "$output" == *"session_start = check: hook in"* ]]
}

@test "setup rejects an unknown mode and a mode without Claude Code" {
	run "$SYNC" setup --yes --session-start always
	[ "$status" -eq 2 ]
	[[ "$output" == *"--session-start needs manual, off, check or update"* ]]
	run "$SYNC" check --session-start check
	[ "$status" -eq 2 ]
	run "$SYNC" setup --agents none --session-start check --non-interactive
	[ "$status" -eq 1 ]
	[[ "$output" == *"--session-start needs Claude Code among the agents"* ]]
}

@test "check reports a hook removed by hand and setup puts it back" {
	"$SYNC" setup --agents claude --session-start update --non-interactive >/dev/null
	"$PYTHON" -c 'import json, sys; from pathlib import Path; path = Path(sys.argv[1]); settings = json.loads(path.read_text()); settings["hooks"].pop("SessionStart"); path.write_text(json.dumps(settings))' "$SETTINGS"
	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"session_start = update, but the hook does not match: eng setup will add the session-start hook"* ]]
	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ "$(session_hooks "$SETTINGS")" = "$HOOK" ]
}

@test "a hook written by hand in another form is replaced by the standard one" {
	"$SYNC" setup --agents claude --non-interactive >/dev/null
	"$PYTHON" -c 'import json, sys; p = sys.argv[1]; d = json.load(open(p)); d["hooks"]["SessionStart"] = [{"hooks": [{"type": "command", "command": "eng session-start"}, {"type": "command", "command": "other.sh"}]}]; json.dump(d, open(p, "w"))' "$SETTINGS"
	run "$SYNC" config set session_start check
	[ "$status" -eq 0 ]
	[ "$(session_hooks "$SETTINGS")" = "$HOOK" ]
	grep -q other.sh "$SETTINGS"
}

@test "settings that are not valid JSON are reported and left untouched" {
	"$SYNC" setup --agents claude --non-interactive >/dev/null
	echo '{"theme": ' >"$SETTINGS"
	run "$SYNC" config set session_start check
	[ "$status" -eq 1 ]
	[[ "$output" == *"session-start hook not changed"*"not readable as JSON"* ]]
	[ "$(cat "$SETTINGS")" = '{"theme": ' ]
}

@test "the hook stays on its computer and never reaches the archive" {
	"$SYNC" setup --agents claude --session-start update --non-interactive >/dev/null
	"$PYTHON" -c 'import json, sys; p = sys.argv[1]; d = json.load(open(p)); d["theme"] = "light"; json.dump(d, open(p, "w"))' "$SETTINGS"
	run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[ "$(json_value "$SHARED/claude/settings.json" '["theme"]')" = '"light"' ]
	[ -z "$(session_hooks "$SHARED/claude/settings.json")" ]
	[ "$(session_hooks "$SETTINGS")" = "$HOOK" ]
}

@test "a hook still in the archive copy reaches no computer and check points it out" {
	"$PYTHON" -c 'import json, sys; p = sys.argv[1]; d = json.load(open(p)); d["hooks"]["SessionStart"] = [{"hooks": [{"type": "command", "command": "eng session-start"}]}]; json.dump(d, open(p, "w"))' "$SHARED/claude/settings.json"
	run "$SYNC" setup --agents claude --non-interactive
	[ "$status" -eq 0 ]
	[ -z "$(session_hooks "$SETTINGS")" ]
	grep -q notify.sh "$SETTINGS"
	[[ "$output" == *"shared/claude/settings.json in the archive still has a session-start hook"* ]]
	# Turning it off here leaves the archive copy as it is.
	"$SYNC" config set session_start off >/dev/null
	run "$SYNC" setup --yes
	[ "$(session_hooks "$SHARED/claude/settings.json")" = "eng session-start" ]
}

@test "check fetches and reports without changing the archive, off does nothing" {
	"$SYNC" setup --agents claude --session-start check --non-interactive >/dev/null
	push_from_other_computer "from the other computer"
	echo '{"theme": "blue", "hooks": {}}' >"$SHARED/claude/settings.json"
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"

	run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 new commit on the remote, not applied (session_start = check): run eng sync shared"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$head" ]
	[ "$(json_value "$SETTINGS" '["theme"]')" = '"dark"' ]

	"$SYNC" config set session_start off >/dev/null
	run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[ -z "$output" ]

	"$SYNC" config set session_start update >/dev/null
	run "$SYNC" session-start
	[[ "$output" == *"downloaded 1 commit"* ]]
	[ "$(json_value "$SETTINGS" '["theme"]')" = '"blue"' ]
}

@test "session start and sync preserve an ignored file when the archive starts tracking it" {
	"$SYNC" setup --agents claude --session-start update --non-interactive >/dev/null
	local other="$TEST_ROOT/other" file=local-preferences.txt before
	before="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	printf '%s\n' "$file" >>"$ENGRAMMA_DIR/.git/info/exclude"
	echo 'local preferences' >"$ENGRAMMA_DIR/$file"
	git clone -q "$(remote_path archive)" "$other"
	echo 'remote preferences' >"$other/$file"
	git -C "$other" add "$file"
	git -C "$other" commit -qm 'Track team preferences'
	git -C "$other" push -q

	run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[[ "$output" == *"on the remote not downloaded"* ]]
	[ "$(cat "$ENGRAMMA_DIR/$file")" = 'local preferences' ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$before" ]

	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"on the remote not applied"* ]]
	[ "$(cat "$ENGRAMMA_DIR/$file")" = 'local preferences' ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$before" ]
}

@test "settings linked to the archive are fine with manual and reported with a choice" {
	echo 'claude/settings.json  ${CLAUDE_HOME}/settings.json' >"$SHARED/links.txt"
	run "$SYNC" setup --agents claude --non-interactive
	[ "$status" -eq 0 ]
	[ -L "$SETTINGS" ]
	[[ "$output" != *"session_start"*"needs"* ]]
	run "$SYNC" config set session_start check
	[ "$status" -eq 1 ]
	[[ "$output" == *"symbolic link to a shared file"* ]]
	[ -z "$(session_hooks "$SHARED/claude/settings.json")" ]
	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"session_start = check needs ~/.claude/settings.json as a file of this computer, not a link"* ]]
}

@test "detach all --uninstall removes the hook and keeps the other hooks" {
	"$SYNC" setup --agents claude --session-start check --non-interactive >/dev/null
	run "$SYNC" detach all --uninstall --dry-run
	[[ "$output" == *"would remove the session-start hook"* ]]
	[ "$(session_hooks "$SETTINGS")" = "$HOOK" ]
	run "$SYNC" detach --yes all --uninstall
	[ "$status" -eq 0 ]
	[[ "$output" == *"removed the session-start hook"* ]]
	[ -z "$(session_hooks "$SETTINGS")" ]
	grep -q notify.sh "$SETTINGS"
}

json_value() {
	"$PYTHON" -c 'import json, sys; data = json.load(open(sys.argv[1])); print(json.dumps(eval("data" + sys.argv[2])))' "$1" "$2"
}

@test "a hook of engramma under another event is not taken for the session-start hook" {
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	local command='[ ! -x ~/.local/bin/engramma ] || ~/.local/bin/engramma session-start'
	printf '{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "%s"}]}]}}\n' "$command" >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	run "$SYNC" config set session_start check
	[ "$status" -eq 0 ]
	python3 -c 'import json, sys; s = json.load(open(sys.argv[1])); assert "SessionStart" in s["hooks"] and "Stop" not in s["hooks"]' "$ENGRAMMA_CLAUDE_HOME/settings.json"
}
