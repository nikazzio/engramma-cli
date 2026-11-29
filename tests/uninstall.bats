#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	GLOBAL="$ENGRAMMA_DIR/global"
	mkdir -p "$GLOBAL/claude" "$GLOBAL/mise" "$ENGRAMMA_DIR/skills/demo"
	cat >"$GLOBAL/links.txt" <<'LINKS'
claude/settings.json ${CLAUDE_HOME}/settings.json unisci
mise/config.toml ${XDG_CONFIG_HOME}/mise/config.toml
LINKS
	printf '{"theme":"dark"}\n' >"$GLOBAL/claude/settings.json"
	printf '[tools]\n' >"$GLOBAL/mise/config.toml"
	printf '# Demo skill\n' >"$ENGRAMMA_DIR/skills/demo/SKILL.md"
	git init -q "$ENGRAMMA_DIR"
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm 'Sample archive'
	git clone -q --bare "$ENGRAMMA_DIR" "$(remote_path archive)"
	git -C "$ENGRAMMA_DIR" remote add origin "$(remote_path archive)"
	git -C "$ENGRAMMA_DIR" push -qu origin main
}

teardown() {
	teardown_sandbox
}

install_fixture() {
	"$SYNC" setup "$ENGRAMMA_DIR" --agents claude --claude-memory on --non-interactive >/dev/null
}

@test "uninstall previews removes unchanged installation files and allows reinstall" {
	install_fixture
	"$SYNC" sync demo >/dev/null
	local settings="$ENGRAMMA_CLAUDE_HOME/settings.json" mise="$XDG_CONFIG_HOME/mise/config.toml"
	local skill="$ENGRAMMA_CLAUDE_HOME/skills/demo" eng="$HOME/.local/bin/eng"
	local archive_selection="$XDG_CONFIG_HOME/engramma/archive"
	local project="$WORKSPACE/alpha" head project_status stash before
	echo stash >"$project/stashed.txt"
	git -C "$project" stash push -qu
	echo local >"$project/local.txt"
	head="$(git -C "$project" rev-parse HEAD)"
	stash="$(git -C "$project" rev-parse refs/stash)"
	project_status="$(git -C "$project" status --porcelain)"
	before="$(snapshot)"

	run "$eng" detach all --uninstall --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"rimuoverei ~/.claude/settings.json"* ]]
	[[ "$output" == *"rimuoverei ~/.config/mise/config.toml"* ]]
	[[ "$output" != *"mise/config.toml: symlink → copia"* ]]
	[ "$(snapshot)" = "$before" ]

	run "$eng" detach all --uninstall
	[ "$status" -eq 0 ]
	[ ! -e "$settings" ]
	[ ! -L "$mise" ]
	[ ! -L "$skill" ]
	[ ! -L "$eng" ]
	[ ! -e "$archive_selection" ]
	[ -f "$GLOBAL/claude/settings.json" ]
	[ "$(cat "$WORKSPACE/docs/guida.md")" = guida ]
	[ ! -L "$WORKSPACE/docs" ]
	[ "$(git -C "$project" rev-parse HEAD)" = "$head" ]
	[ "$(git -C "$project" rev-parse refs/stash)" = "$stash" ]
	[ "$(git -C "$project" status --porcelain)" = "$project_status" ]

	install_fixture
	"$SYNC" sync demo >/dev/null
	[ -f "$settings" ]
	[ -L "$mise" ]
	[ -L "$skill" ]
	[ -L "$eng" ]
	[ -L "$WORKSPACE/docs" ]
	[ "$(git -C "$project" status --porcelain)" = "$project_status" ]
}

@test "uninstall keeps edited files and links and pre-existing settings" {
	local settings="$ENGRAMMA_CLAUDE_HOME/settings.json" mise="$XDG_CONFIG_HOME/mise/config.toml"
	mkdir -p "$HOME/.local/bin"
	printf '#!/bin/sh\nexit 0\n' >"$HOME/.local/bin/copilot"
	chmod +x "$HOME/.local/bin/copilot"
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	printf '{"theme":"dark","userSetting":true}\n' >"$settings"
	"$SYNC" setup "$ENGRAMMA_DIR" --agents claude,copilot --claude-memory on --non-interactive >/dev/null
	local instructions="$COPILOT_HOME/copilot-instructions.md"
	[ -f "$instructions" ]
	printf '\nmy changes\n' >>"$instructions"

	# A link edited by hand can still point into the same archive.
	ln -sfn "$GLOBAL/claude/settings.json" "$mise"
	local manual_command="$(realpath "$BATS_TEST_DIRNAME/../bin")"
	ln -sfn "$manual_command" "$HOME/.local/bin/eng"
	run "$SYNC" detach all --uninstall
	[ "$status" -eq 0 ]
	[[ "$output" == *"conservato"*"copilot-instructions.md"* ]]
	grep -q 'my changes' "$instructions"
	grep -q 'userSetting' "$settings"
	[ "$(readlink "$mise")" = "$GLOBAL/claude/settings.json" ]
	[ "$(readlink "$HOME/.local/bin/eng")" = "$manual_command" ]
}

@test "failure removing a recorded file keeps the command and selection for retry" {
	install_fixture
	export UNINSTALL_BLOCKED="$ENGRAMMA_CLAUDE_HOME/settings.json"
	cat >"$TEST_ROOT/rm" <<'STUB'
#!/usr/bin/env bash
[[ "${!#}" != "$UNINSTALL_BLOCKED" ]] || exit 1
exec /bin/rm "$@"
STUB
	chmod +x "$TEST_ROOT/rm"
	PATH="$TEST_ROOT:$PATH" run "$SYNC" detach all --uninstall
	[ "$status" -eq 1 ]
	[[ "$output" == *"impossibile rimuovere"* ]]
	[ -f "$UNINSTALL_BLOCKED" ]
	[ -L "$HOME/.local/bin/eng" ]
	[ -f "$XDG_CONFIG_HOME/engramma/archive" ]

	export UNINSTALL_BLOCKED=""
	run "$SYNC" detach all --uninstall
	[ "$status" -eq 0 ]
	[ ! -e "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
	[ ! -L "$HOME/.local/bin/eng" ]
}

@test "uninstall of an alternate archive preserves the active installation" {
	install_fixture
	local alternate="$TEST_ROOT/alt"
	git clone -q "$(remote_path archive)" "$alternate"

	run "$SYNC" --data-dir "$alternate" detach all --uninstall
	[ "$status" -eq 1 ]
	[[ "$output" == *"seleziona l’archivio attivo"* ]]
	[ -L "$HOME/.local/bin/eng" ]
	[ "$(cat "$XDG_CONFIG_HOME/engramma/archive")" = "$ENGRAMMA_DIR" ]
	[ -f "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
}
