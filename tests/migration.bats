#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	mkdir -p "$HOME/.local/bin"
	printf '#!/bin/sh\nexit 0\n' >"$HOME/.local/bin/claude"
	chmod +x "$HOME/.local/bin/claude"
}

teardown() {
	teardown_sandbox
}

@test "legacy archive migration preserves the archive through interruption retry and rollback" {
	local old="$ENGRAMMA_DIR/program" archive_remote="$TEST_ROOT/archive.git"
	local settings="$ENGRAMMA_CLAUDE_HOME/settings.json" config="$ENGRAMMA_DIR/global"
	local command_link="$HOME/.local/bin/eng" hook_path="$HOME/.local/bin/engramma"
	local old_memory before_status before_head before_stash before_project_git
	program="$(realpath "$BATS_TEST_DIRNAME/..")"
	link_log="$TEST_ROOT/link-register"
	mkdir -p "$old/bin" "$old/completions" "$config/claude" "$ENGRAMMA_CLAUDE_HOME" "$WORKSPACE"
	printf '#!/bin/sh\nprintf "legacy demo\\n"\n' >"$old/bin/sync.sh"
	chmod +x "$old/bin/sync.sh"
	touch "$old/completions/eng.bash" "$old/completions/_eng"
	printf '/backup/\n' >"$ENGRAMMA_DIR/.gitignore"
	mkdir -p "$ENGRAMMA_DIR/backup"
	echo preserved >"$ENGRAMMA_DIR/backup/ignored.md"
	echo prototype >"$old/prototype.md"
	printf 'boost # legacy example\n' >"$config/integrations.txt"
	printf 'claude/settings.json ${CLAUDE_HOME}/settings.json merge\n' >"$config/links.txt"
	printf '{"theme":"dark","hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"%s session-start"}]}]}}\n' "$hook_path" >"$config/claude/settings.json"
	cp "$config/claude/settings.json" "$settings"
	sed -i 's/"dark"/"light"/' "$settings"

	# Switch the command and completion links with a register for rollback.
	data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
	destinations=(
		"$HOME/.local/bin/eng"
		"$HOME/.local/bin/engramma"
		"$data_dir/bash-completion/completions/eng"
		"$data_dir/bash-completion/completions/engramma"
		"$data_dir/zsh/site-functions/_eng"
	)
	new_targets=(
		"${ENG_TEST_BINARY:-$program/bin/sync.sh}"
		"${ENG_TEST_BINARY:-$program/bin/sync.sh}"
		"$program/completions/eng.bash"
		"$program/completions/eng.bash"
		"$program/completions/_eng"
	)

	record_links() (
		umask 077
		local i
		for i in "${!destinations[@]}"; do
			[[ -L "${destinations[i]}" && -f "${new_targets[i]}" ]] || return 1
		done
		mkdir -- "$link_log" || return 1
		for i in "${!destinations[@]}"; do
			readlink -- "${destinations[i]}" >"$link_log/$i" || return 1
		done
		touch -- "$link_log/complete"
	)

	switch_links() (
		local direction="$1" i old current target staging=""
		[[ "$direction" == new || "$direction" == old ]] || return 1
		[[ -f "$link_log/complete" ]] || return 1
		trap 'if [[ -n "$staging" ]]; then rm -f -- "$staging/link"; rmdir -- "$staging"; fi' EXIT
		for i in "${!destinations[@]}"; do
			old="$(cat -- "$link_log/$i")" || return 1
			current="$(readlink -- "${destinations[i]}")" || return 1
			if [[ "$current" != "$old" && "$current" != "${new_targets[i]}" ]]; then
				printf 'Link changed: %s\n' "${destinations[i]}" >&2
				return 1
			fi
			target="$old"
			[[ "$direction" != new ]] || target="${new_targets[i]}"
			[[ "$current" != "$target" ]] || continue
			staging="$(mktemp -d -- "${destinations[i]}.engramma-XXXXXXXX")" || return 1
			ln -sT -- "$target" "$staging/link" &&
				mv -T -- "$staging/link" "${destinations[i]}" &&
				rmdir -- "$staging" || return 1
			staging=""
		done
	)
	local i target
	for i in "${!destinations[@]}"; do
		target="$old/${new_targets[i]#"$program"/}"
		if ((i < 2)); then
			target="$old/bin/sync.sh"
		fi
		mkdir -p "${destinations[i]%/*}"
		ln -s "$target" "${destinations[i]}"
	done

	git init -q "$ENGRAMMA_DIR"
	git -C "$ENGRAMMA_DIR" add .gitignore workspaces global program/bin program/completions
	git -C "$ENGRAMMA_DIR" commit -qm 'mixed archive'
	git clone -q --bare "$ENGRAMMA_DIR" "$archive_remote"
	git -C "$ENGRAMMA_DIR" remote add origin "$archive_remote"
	git -C "$ENGRAMMA_DIR" fetch -q origin
	git -C "$ENGRAMMA_DIR" branch -q -u origin/main
	git clone -q -b develop "$(remote_path alpha)" "$WORKSPACE/alpha"
	echo before >"$WORKSPACE/alpha/previous"
	git -C "$WORKSPACE/alpha" stash push -qu
	echo changed >"$WORKSPACE/alpha/current"
	before_head="$(git -C "$WORKSPACE/alpha" rev-parse HEAD)"
	before_status="$(git -C "$WORKSPACE/alpha" status --porcelain)"
	before_stash="$(git -C "$WORKSPACE/alpha" rev-parse refs/stash)"
	before_project_git="$(stat -c %i "$WORKSPACE/alpha/.git")"
	old_memory="$(memory_dir_for "$WORKSPACE/alpha")"
	mkdir -p "${old_memory%/*}"
	ln -s "$NOTES/memory/alpha" "$old_memory"

	cp -a "$ENGRAMMA_DIR" "$TEST_ROOT/backup"
	cp "$settings" "$TEST_ROOT/settings-before"
	cmp "$TEST_ROOT/backup/backup/ignored.md" "$ENGRAMMA_DIR/backup/ignored.md"
	cmp "$TEST_ROOT/backup/program/prototype.md" "$old/prototype.md"
	run "$SYNC" --data-dir "$ENGRAMMA_DIR" setup --dry-run
	[ "$status" -eq 1 ]
	[[ "$output" == *"point to another copy of the program"* ]]

	record_links
	mkdir -p "$TEST_ROOT/bin"
	cat >"$TEST_ROOT/bin/mv" <<'STOP'
#!/usr/bin/env bash
[[ "${!#}" != "$STOP_LINK" ]] || exit 1
exec /bin/mv "$@"
STOP
	chmod +x "$TEST_ROOT/bin/mv"
	PATH="$TEST_ROOT/bin:$PATH" STOP_LINK="$hook_path" run switch_links new
	[ "$status" -eq 1 ]
	[ "$(readlink "$command_link")" = "${ENG_TEST_BINARY:-$program/bin/sync.sh}" ]
	[ "$(readlink "$hook_path")" = "$old/bin/sync.sh" ]

	switch_links new
	switch_links new
	for i in "${!destinations[@]}"; do
		[ "$(readlink "${destinations[i]}")" = "${new_targets[i]}" ]
	done
	run "$SYNC" setup "$ENGRAMMA_DIR" --agents claude --claude-memory on --non-interactive
	[ "$status" -eq 1 ]
	[[ "$output" == *"theme: conflict"* ]]
	cmp "$settings" "$TEST_ROOT/settings-before"
	cp "$settings" "$config/claude/settings.json"
	run "$SYNC" setup --non-interactive
	[ "$status" -eq 0 ]
	[ "$("$command_link" --print-data-dir)" = "$ENGRAMMA_DIR" ]
	[ "$("$command_link" --version)" = "$("$SYNC" --version)" ]
	run "$command_link" sync demo --non-interactive
	[ "$status" -eq 0 ]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse HEAD)" = "$before_head" ]
	[ "$(git -C "$WORKSPACE/alpha" status --porcelain)" = "$before_status" ]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse refs/stash)" = "$before_stash" ]
	[ "$(stat -c %i "$WORKSPACE/alpha/.git")" = "$before_project_git" ]
	[ "$(readlink "$old_memory")" = "$NOTES/memory/alpha" ]
	grep -q light "$settings"
	grep -q boost "$config/integrations.txt"
	run "$hook_path" session-start
	[ "$status" -eq 0 ]

	echo 'note after cutover' >"$NOTES/docs/new.md"
	switch_links old
	for i in "${!destinations[@]}"; do
		[ "$(readlink "${destinations[i]}")" = "$(cat "$link_log/$i")" ]
	done
	[ "$("$command_link")" = 'legacy demo' ]
	[ "$(cat "$WORKSPACE/docs/new.md")" = 'note after cutover' ]
	cmp "$TEST_ROOT/backup/backup/ignored.md" "$ENGRAMMA_DIR/backup/ignored.md"
	cmp "$TEST_ROOT/backup/program/prototype.md" "$old/prototype.md"
}
