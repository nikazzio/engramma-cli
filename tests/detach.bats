#!/usr/bin/env bats

# Cancellation, partial failure and retry of detach and uninstall.

load helpers

setup() {
	setup_sandbox
	unset ENGRAMMA_VERBOSE
	mkdir -p "$HOME/.local/bin"
	printf '#!/bin/sh\nexit 0\n' >"$HOME/.local/bin/claude"
	chmod +x "$HOME/.local/bin/claude"
	SHARED="$ENGRAMMA_DIR/shared"
	mkdir -p "$SHARED/claude" "$SHARED/mise" "$ENGRAMMA_DIR/skills/first" "$ENGRAMMA_DIR/skills/second"
	cat >"$SHARED/links.txt" <<'LINKS'
claude/settings.json ${CLAUDE_HOME}/settings.json merge
mise/config.toml ${XDG_CONFIG_HOME}/mise/config.toml
LINKS
	printf '{"theme":"dark"}\n' >"$SHARED/claude/settings.json"
	printf '[tools]\n' >"$SHARED/mise/config.toml"
	echo first >"$ENGRAMMA_DIR/skills/first/SKILL.md"
	echo second >"$ENGRAMMA_DIR/skills/second/SKILL.md"
	git init -q "$ENGRAMMA_DIR"
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm 'Sample archive'
	git clone -q --bare "$ENGRAMMA_DIR" "$(remote_path archive)"
	git -C "$ENGRAMMA_DIR" remote add origin "$(remote_path archive)"
	git -C "$ENGRAMMA_DIR" push -qu origin main
	"$SYNC" setup "$ENGRAMMA_DIR" --agents claude --claude-memory on --yes >/dev/null
	"$SYNC" sync --yes demo >/dev/null

	SKILLS="$ENGRAMMA_CLAUDE_HOME/skills"
	MISE="$XDG_CONFIG_HOME/mise/config.toml"
	SELECTION="$XDG_CONFIG_HOME/engramma/archive"
	COMMAND="$HOME/.local/bin/eng"
	MEMORY="$(memory_dir_for "$WORKSPACE/alpha")"
}

teardown() {
	chmod -R u+rwx "$HOME" 2>/dev/null || true
	teardown_sandbox
}

# The command and the archive selection, needed to repeat a failed detach.
still_installed() {
	[ -L "$COMMAND" ] && [ "$(cat "$SELECTION")" = "$ENGRAMMA_DIR" ]
}

# Nothing on this computer points into the archive and no staging folder is left.
fully_detached() {
	[ -z "$(find "$HOME" -lname "$ENGRAMMA_DIR/*")" ] && no_staging
}

no_staging() {
	[ -z "$(find "$HOME" -name '*.engramma-*' -not -name '.engramma-*.md')" ]
}

@test "every answer but yes leaves the detach undone" {
	local before target answer
	before="$(snapshot)"
	for target in demo shared all "all --uninstall"; do
		# Enter, no, an unknown word, Esc.
		for answer in '\n' 'n\n' 'later\n' '\033\n'; do
			run_in_terminal 110 "$answer" "\"\$SYNC\" detach $target --plain"
			[ "$status" -eq 0 ]
			[[ "$output" == *"[y/N]"*"Nothing changed."* ]]
			[ "$(snapshot)" = "$before" ]
		done
	done
}

@test "Ctrl+C at the detach question changes nothing" {
	local before target
	before="$(snapshot)"
	for target in demo shared all "all --uninstall"; do
		type_in_terminal "\"\$SYNC\" detach $target --plain" "$(shown '[y/N]')" '\003'
		[ "$status" -eq 130 ]
		[ "$(snapshot)" = "$before" ]
	done
}

@test "a workspace file that cannot be copied stays linked while the others are detached" {
	fail_program cp "$NOTES/docs"
	run "$SYNC" detach demo --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"docs: copy failed, the symlink stays"* ]]
	[ "$(readlink "$WORKSPACE/docs")" = "$NOTES/docs" ]
	[ ! -L "$WORKSPACE/.claude" ]
	[ "$(cat "$WORKSPACE/.claude/CLAUDE.md")" = "# demo" ]
	[ ! -L "$MEMORY" ]
	[ "$(cat "$WORKSPACE/alpha/CLAUDE.local.md")" = "alpha note" ]
	no_staging

	# The retry completes the work and keeps what was edited in between.
	echo edited >"$WORKSPACE/.claude/CLAUDE.md"
	repair_programs
	run "$SYNC" detach demo --yes
	[ "$status" -eq 0 ]
	[ ! -L "$WORKSPACE/docs" ]
	[ "$(cat "$WORKSPACE/docs/guide.md")" = guide ]
	[ "$(cat "$WORKSPACE/.claude/CLAUDE.md")" = edited ]
	[ -L "$SKILLS/first" ]
	still_installed
}

@test "a folder that cannot be written keeps its shared link and the retry detaches it" {
	chmod a-w "${MISE%/*}"
	run "$SYNC" detach shared --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"mise/config.toml: "* ]]
	[ "$(readlink "$MISE")" = "$SHARED/mise/config.toml" ]
	[ ! -L "$SKILLS/first" ]
	[ "$(cat "$SKILLS/second/SKILL.md")" = second ]
	still_installed

	chmod u+w "${MISE%/*}"
	run "$SYNC" detach shared --yes
	[ "$status" -eq 0 ]
	[ ! -L "$MISE" ]
	[ "$(cat "$MISE")" = "[tools]" ]
	[ -L "$WORKSPACE/docs" ]
	still_installed
	no_staging
}

@test "detach all keeps the command and the archive selection until every link is replaced" {
	fail_program cp "$ENGRAMMA_DIR/skills/second"
	run "$SYNC" detach all --yes
	[ "$status" -eq 1 ]
	[ "$(readlink "$SKILLS/second")" = "$ENGRAMMA_DIR/skills/second" ]
	[ ! -L "$SKILLS/first" ]
	[ ! -L "$WORKSPACE/docs" ]
	still_installed
	no_staging

	repair_programs
	run "$SYNC" detach all --yes
	[ "$status" -eq 0 ]
	fully_detached
	[ ! -e "$SELECTION" ]
	[ ! -L "$COMMAND" ]
}

@test "detach all keeps the archive selection when a command cannot be removed" {
	chmod a-w "$HOME/.local/bin"
	run "$SYNC" detach all --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot remove ~/.local/bin/eng"* ]]
	still_installed
	[ ! -L "$WORKSPACE/docs" ]

	chmod u+w "$HOME/.local/bin"
	run "$COMMAND" detach all --yes
	[ "$status" -eq 0 ]
	fully_detached
	[ ! -e "$SELECTION" ]
	[ ! -L "$COMMAND" ]
}

@test "uninstall stops before the links when a recorded file cannot be removed" {
	local records="$XDG_STATE_HOME/engramma/installation"
	chmod a-w "$SKILLS"
	run "$SYNC" detach all --uninstall --yes
	[ "$status" -eq 1 ]
	[ -L "$SKILLS/first" ]
	[ -L "$WORKSPACE/docs" ]
	[ "$(cat "$SELECTION")" = "$ENGRAMMA_DIR" ]
	[ -n "$(find "$records" -type f)" ]

	chmod u+w "$SKILLS"
	run "$SYNC" detach all --uninstall --yes
	[ "$status" -eq 0 ]
	fully_detached
	[ ! -e "$SKILLS/first" ]
	[ ! -e "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
	[ ! -e "$SELECTION" ]
	[ -z "$(find "$records" -type f)" ]
}
