#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	mkdir -p "$HOME/.local/bin"
	printf '#!/bin/sh\nexit 0\n' >"$HOME/.local/bin/claude"
	chmod +x "$HOME/.local/bin/claude"
	SHARED="$ENGRAMMA_DIR/shared"
	mkdir -p "$SHARED/claude" "$SHARED/mise" "$ENGRAMMA_DIR/skills/demo"
	archive_links 'claude/settings.json ${CLAUDE_HOME}/settings.json merge' 'mise/config.toml ${XDG_CONFIG_HOME}/mise/config.toml'
	printf '{"theme":"dark"}\n' >"$SHARED/claude/settings.json"
	printf '[tools]\n' >"$SHARED/mise/config.toml"
	printf '# Demo skill\n' >"$ENGRAMMA_DIR/skills/demo/SKILL.md"
	git init -q "$ENGRAMMA_DIR"
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm 'Sample archive'
	git clone -q --bare "$ENGRAMMA_DIR" "$(remote_path archive)"
	git -C "$ENGRAMMA_DIR" remote add origin "$(remote_path archive)"
	git -C "$ENGRAMMA_DIR" push -qu origin main
}

teardown() {
	chmod -R u+rwx "$XDG_STATE_HOME" 2>/dev/null || true
	teardown_sandbox
}

install_fixture() {
	"$SYNC" setup "$ENGRAMMA_DIR" --agents claude --claude-memory on --yes >/dev/null
}

@test "uninstall previews removes unchanged installation files and allows reinstall" {
	install_fixture
	"$SYNC" sync --yes demo >/dev/null
	local settings="$ENGRAMMA_CLAUDE_HOME/settings.json" mise="$XDG_CONFIG_HOME/mise/config.toml"
	local rule="$ENGRAMMA_CLAUDE_HOME/rules/engramma.md"
	[ -f "$rule" ]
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
	[[ "$output" == *"would remove ~/.claude/settings.json"* ]]
	[[ "$output" == *"would remove ~/.config/mise/config.toml"* ]]
	[[ "$output" != *"mise/config.toml: symlink -> copia"* ]]
	[ "$(snapshot)" = "$before" ]

	run "$eng" detach all --uninstall
	[ "$status" -eq 1 ]
	[[ "$output" == *"Nothing changed. Apply this plan with --yes."* ]]
	[ "$(snapshot)" = "$before" ]
	run "$eng" detach all --uninstall --yes
	[ "$status" -eq 0 ]
	[ ! -e "$settings" ]
	[ ! -e "$rule" ]
	[ ! -L "$mise" ]
	[ ! -L "$skill" ]
	[ ! -L "$eng" ]
	[ ! -e "$archive_selection" ]
	[ -f "$SHARED/claude/settings.json" ]
	[ "$(cat "$WORKSPACE/docs/guide.md")" = guide ]
	[ ! -L "$WORKSPACE/docs" ]
	[ "$(git -C "$project" rev-parse HEAD)" = "$head" ]
	[ "$(git -C "$project" rev-parse refs/stash)" = "$stash" ]
	[ "$(git -C "$project" status --porcelain)" = "$project_status" ]

	install_fixture
	"$SYNC" sync --yes demo >/dev/null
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
	"$SYNC" setup "$ENGRAMMA_DIR" --agents claude,copilot --claude-memory on --yes >/dev/null
	local instructions="$COPILOT_HOME/copilot-instructions.md"
	[ -f "$instructions" ]
	printf '\nmy changes\n' >>"$instructions"

	# A link edited by hand can still point into the same archive.
	ln -sfn "$SHARED/claude/settings.json" "$mise"
	local manual_command="$(realpath "$BATS_TEST_DIRNAME/../bin")"
	ln -sfn "$manual_command" "$HOME/.local/bin/eng"
	run "$SYNC" detach --yes all --uninstall
	[ "$status" -eq 0 ]
	[[ "$output" == *"kept"*"copilot-instructions.md"* ]]
	grep -q 'my changes' "$instructions"
	grep -q 'userSetting' "$settings"
	[ "$(readlink "$mise")" = "$SHARED/claude/settings.json" ]
	[ "$(readlink "$HOME/.local/bin/eng")" = "$manual_command" ]
}

@test "failure removing a recorded file keeps the command and selection for retry" {
	install_fixture
	local settings="$ENGRAMMA_CLAUDE_HOME/settings.json"
	export UNINSTALL_FAILED="$TEST_ROOT/failed-once"
	cat >"$TEST_ROOT/rm" <<'STUB'
#!/usr/bin/env bash
last="${!#}"
if [[ "${last##*/}" == *settings.json* && ! -e "$UNINSTALL_FAILED" ]]; then
	: >"$UNINSTALL_FAILED"
	exit 1
fi
exec /bin/rm "$@"
STUB
	chmod +x "$TEST_ROOT/rm"
	PATH="$TEST_ROOT:$PATH" run "$SYNC" detach --yes all --uninstall
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot remove"* ]]
	[ -f "$settings" ]
	[ -z "$(find "$ENGRAMMA_CLAUDE_HOME" -name '.settings.json.engramma-*')" ]
	[ -L "$HOME/.local/bin/eng" ]
	[ -f "$XDG_CONFIG_HOME/engramma/archive" ]

	run "$SYNC" detach --yes all --uninstall
	[ "$status" -eq 0 ]
	[ ! -e "$settings" ]
	[ ! -L "$HOME/.local/bin/eng" ]
}

@test "a retry keeps the edited link that the failed attempt kept" {
	install_fixture
	"$SYNC" sync --yes demo >/dev/null
	local mise="$XDG_CONFIG_HOME/mise/config.toml"
	ln -sfn "$SHARED/claude/settings.json" "$mise"
	# Detaching the workspace notes fails after the recorded files are handled.
	printf '#!/bin/sh\nexit 1\n' >"$TEST_ROOT/cp"
	chmod +x "$TEST_ROOT/cp"
	PATH="$TEST_ROOT:$PATH" run "$SYNC" detach --yes all --uninstall
	[ "$status" -eq 1 ]
	[ "$(readlink "$mise")" = "$SHARED/claude/settings.json" ]

	run "$SYNC" detach --yes all --uninstall
	[ "$status" -eq 0 ]
	[ "$(readlink "$mise")" = "$SHARED/claude/settings.json" ]
	[ ! -L "$WORKSPACE/docs" ]
	[ -d "$XDG_STATE_HOME/engramma/installation" ]
	[ -z "$(find "$XDG_STATE_HOME/engramma/installation" -type f)" ]
}

@test "a settings file rewritten during uninstall is kept" {
	install_fixture
	local settings="$ENGRAMMA_CLAUDE_HOME/settings.json"
	# The agent replaces the file right when Engramma removes it.
	export UNINSTALL_SETTINGS="$settings"
	cat >"$TEST_ROOT/rm" <<'STUB'
#!/usr/bin/env bash
last="${!#}"
if [[ "${last##*/}" == *settings.json* && ! -e "$UNINSTALL_SETTINGS.late" ]]; then
	: >"$UNINSTALL_SETTINGS.late"
	printf '{"late":true}\n' >"$UNINSTALL_SETTINGS.new"
	/bin/mv -f "$UNINSTALL_SETTINGS.new" "$UNINSTALL_SETTINGS"
fi
exec /bin/rm "$@"
STUB
	chmod +x "$TEST_ROOT/rm"
	PATH="$TEST_ROOT:$PATH" run "$SYNC" detach --yes all --uninstall
	[ "$status" -eq 0 ]
	grep -q late "$settings"
}

@test "a settings file edited in place during uninstall is restored" {
	install_fixture
	local settings="$ENGRAMMA_CLAUDE_HOME/settings.json"
	# The agent still holds the file open and writes after it was moved.
	export UNINSTALL_SETTINGS="$settings"
	cat >"$TEST_ROOT/mv" <<'STUB'
#!/usr/bin/env bash
/bin/mv "$@" || exit
if [[ "${@: -2:1}" == "$UNINSTALL_SETTINGS" ]]; then
	printf '{"late":true}\n' >>"${!#}"
fi
STUB
	chmod +x "$TEST_ROOT/mv"
	PATH="$TEST_ROOT:$PATH" run "$SYNC" detach --yes all --uninstall
	[ "$status" -eq 0 ]
	[[ "$output" == *"changed during the uninstall"* ]]
	grep -q late "$settings"
	[ -z "$(find "$ENGRAMMA_CLAUDE_HOME" -name '.settings.json.engramma-*')" ]
}

@test "after uninstall another clone of the archive can be installed" {
	install_fixture
	"$SYNC" detach --yes all --uninstall >/dev/null
	local clone="$TEST_ROOT/clone"
	git clone -q "$(remote_path archive)" "$clone"

	run "$SYNC" setup "$clone" --agents claude --claude-memory on --yes
	[ "$status" -eq 0 ]
	[[ "$output" != *"from another source"* ]]
	grep -q dark "$ENGRAMMA_CLAUDE_HOME/settings.json"
}

@test "a settings file kept by uninstall still blocks another clone" {
	install_fixture
	local settings="$ENGRAMMA_CLAUDE_HOME/settings.json"
	printf '{"theme":"dark","userSetting":true}\n' >"$settings"
	"$SYNC" detach --yes all --uninstall >/dev/null
	local clone="$TEST_ROOT/clone"
	git clone -q "$(remote_path archive)" "$clone"

	run "$SYNC" setup "$clone" --agents claude --claude-memory on --yes
	[[ "$output" == *"from another source"* ]]
	grep -q userSetting "$settings"
}

@test "an unreadable registry stops preview and uninstall" {
	install_fixture
	local registry
	registry="$(find "$XDG_STATE_HOME/engramma/installation" -mindepth 1 -maxdepth 1 -type d)"
	[ -n "$registry" ]
	chmod 000 "$registry"

	run "$SYNC" detach all --uninstall --dry-run
	[ "$status" -ne 0 ]
	[[ "$output" == *"installation record unreadable"* ]]
	[[ "$output" != *"symlink -> copia"* ]]

	run "$SYNC" detach --yes all --uninstall
	chmod 700 "$registry"
	[ "$status" -ne 0 ]
	[[ "$output" == *"installation record unreadable"* ]]
	[ -f "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
	[ -L "$HOME/.local/bin/eng" ]
	[ -f "$XDG_CONFIG_HOME/engramma/archive" ]
}

@test "uninstall of an alternate archive preserves the active installation" {
	install_fixture
	local alternate="$TEST_ROOT/alt"
	git clone -q "$(remote_path archive)" "$alternate"

	run "$SYNC" --data-dir "$alternate" detach --yes all --uninstall
	[ "$status" -eq 1 ]
	[[ "$output" == *"select the active archive"* ]]
	[ -L "$HOME/.local/bin/eng" ]
	[ "$(cat "$XDG_CONFIG_HOME/engramma/archive")" = "$ENGRAMMA_DIR" ]
	[ -f "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
}
