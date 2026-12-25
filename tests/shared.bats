#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	SHARED="$ENGRAMMA_DIR/shared"
	CONFIG="$XDG_CONFIG_HOME"
	mkdir -p "$SHARED/claude" "$SHARED/mise"
	echo '{"theme": "dark"}' >"$SHARED/claude/settings.json"
	echo '[tools]' >"$SHARED/mise/config.toml"
	cat >"$SHARED/links.txt" <<'EOF'
# <file in shared/> <destination>
claude/settings.json  ${CLAUDE_HOME}/settings.json
mise/config.toml      ${XDG_CONFIG_HOME}/mise/config.toml
EOF
}

teardown() {
	teardown_sandbox
}

@test "links the shared configuration on a fresh machine, without a workspace" {
	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[[ "$output" == *"shared files"* ]]
	[[ "$output" != *"command not found"* ]]
	[ "$(readlink "$ENGRAMMA_CLAUDE_HOME/settings.json")" = "$SHARED/claude/settings.json" ]
	[ "$(readlink "$CONFIG/mise/config.toml")" = "$SHARED/mise/config.toml" ]
	[ ! -e "$WORKSPACE" ]

	run "$SYNC" check
	[ "$status" -eq 0 ]
}

@test "shared is a target like a workspace: check, sync and detach" {
	run "$SYNC" check shared
	[ "$status" -eq 1 ]
	[[ "$output" != *"Unknown workspace"* ]]
	[[ "$output" == *"shared files"* ]]
	[ ! -e "$ENGRAMMA_CLAUDE_HOME/settings.json" ]

	run "$SYNC" sync --yes shared
	[ "$status" -eq 0 ]
	[ "$(readlink "$ENGRAMMA_CLAUDE_HOME/settings.json")" = "$SHARED/claude/settings.json" ]
	[ ! -e "$WORKSPACE" ]

	run "$SYNC" shared
	[ "$status" -eq 0 ]
	run "$SYNC" check shared
	[ "$status" -eq 0 ]

	run "$SYNC" sync --yes shared demo
	[ "$status" -eq 2 ]

	run "$SYNC" detach --yes shared
	[ "$status" -eq 0 ]
	[ ! -L "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
	[ "$(cat "$ENGRAMMA_CLAUDE_HOME/settings.json")" = '{"theme": "dark"}' ]
}

@test "first workspace sync previews and links project context without setting up the workstation" {
	run "$SYNC" sync demo --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"clones from"* && "$output" == *"set up this computer: "* ]]
	[ ! -e "$WORKSPACE" ]
	[ ! -e "$HOME/.local/bin/eng" ]

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"set up this computer: "* ]]
	[ -L "$WORKSPACE/docs" ]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ ! -e "$HOME/.local/bin/eng" ]
	[ ! -e "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
	[ ! -e "$CONFIG/mise/config.toml" ]

	run "$SYNC" sync --yes shared
	[ "$status" -eq 0 ]
	[ -L "$HOME/.local/bin/eng" ]
	[ "$(readlink "$ENGRAMMA_CLAUDE_HOME/settings.json")" = "$SHARED/claude/settings.json" ]
}

@test "workspace sync receives shared changes and applies them only on request" {
	use_merged_settings
	git init -q "$ENGRAMMA_DIR"
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	local remote="$(remote_path archive)" publisher="$TEST_ROOT/publisher"
	git clone -q --bare "$ENGRAMMA_DIR" "$remote"
	git -C "$ENGRAMMA_DIR" remote add origin "$remote"
	git -C "$ENGRAMMA_DIR" push -qu origin main
	"$SYNC" setup --yes >/dev/null
	"$SYNC" sync --yes demo >/dev/null
	git clone -q "$remote" "$publisher"
	echo '{"theme": "light"}' >"$publisher/shared/claude/settings.json"
	git -C "$publisher" commit -qam "change shared theme"
	git -C "$publisher" push -q

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"shared updates received, to apply them: eng sync shared"* ]]
	[ "$(json_value "$SHARED/claude/settings.json" '["theme"]')" = '"light"' ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["theme"]')" = '"dark"' ]

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["theme"]')" = '"dark"' ]

	run "$SYNC" sync --yes shared
	[ "$status" -eq 0 ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["theme"]')" = '"light"' ]
}

@test "a second shared run changes nothing" {
	"$SYNC" setup --yes >/dev/null
	local before
	before="$(snapshot)"

	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ "$(snapshot)" = "$before" ]
}

@test "shared dry run and check change nothing" {
	local before
	before="$(snapshot)"

	run "$SYNC" setup --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"symlink to"* ]]

	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"symlink missing"* ]]
	[ "$(snapshot)" = "$before" ]
}

@test "replaces a real file identical to engramma with a link" {
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	cp "$SHARED/claude/settings.json" "$ENGRAMMA_CLAUDE_HOME/settings.json"

	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ "$(readlink "$ENGRAMMA_CLAUDE_HOME/settings.json")" = "$SHARED/claude/settings.json" ]
}

@test "never overwrites a real file that differs from engramma" {
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	echo '{"theme": "light"}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"

	run "$SYNC" setup --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"a program replaced the symlink with a different file"* ]]
	[[ "$output" == *"eng conflicts shared"* ]]
	[ ! -L "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
	[ "$(cat "$ENGRAMMA_CLAUDE_HOME/settings.json")" = '{"theme": "light"}' ]
	[ "$(cat "$SHARED/claude/settings.json")" = '{"theme": "dark"}' ]

	run "$SYNC" check
	[ "$status" -eq 1 ]
}

@test "interactive diffs and install hints stay out of the log" {
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	echo '{"theme":"computer-private-value"}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	echo 'other-tool # echo other-private-value' >"$SHARED/requires.txt"
	run_in_terminal 64 'y\nd\ns\n' '"$SYNC" sync shared --plain'
	[[ "$output" == *"computer-private-value"* && "$output" == *"echo other-private-value"* ]]
	run "$SYNC" log
	[ "$status" -eq 0 ]
	[[ "$output" != *"private-value"* ]]
}

@test "keeps the local file when copying it into engramma fails" {
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	echo '{"theme": "light"}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	chmod 444 "$SHARED/claude/settings.json"

	run_in_terminal 120 'y\nc\n' "$SYNC" sync shared
	chmod 644 "$SHARED/claude/settings.json"
	[ ! -L "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
	[ "$(cat "$ENGRAMMA_CLAUDE_HOME/settings.json")" = '{"theme": "light"}' ]
	[[ "$output" == *"copy into engramma failed"* ]]
}

@test "keeps the local file when its backup fails" {
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	echo '{"theme": "light"}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	mkdir -p "$XDG_STATE_HOME/engramma"
	echo "not a directory" >"$XDG_STATE_HOME/engramma/backup"

	run_in_terminal 120 'y\ne\n' "$SYNC" sync shared
	[ ! -L "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
	[ "$(cat "$ENGRAMMA_CLAUDE_HOME/settings.json")" = '{"theme": "light"}' ]
	[[ "$output" == *"backup failed"* ]]
}

@test "leaves a shared link pointing elsewhere untouched" {
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	ln -s /tmp/elsewhere.json "$ENGRAMMA_CLAUDE_HOME/settings.json"

	run "$SYNC" setup --yes
	[[ "$output" == *"not to engramma: leaving it alone"* ]]
	[ "$(readlink "$ENGRAMMA_CLAUDE_HOME/settings.json")" = /tmp/elsewhere.json ]
}

@test "a changed destination moves the link and keeps files that are not its own" {
	git init -q "$ENGRAMMA_DIR"
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	"$SYNC" setup --yes >/dev/null
	local old="$CONFIG/mise/config.toml" new="$CONFIG/mise/conf.d/engramma.toml"
	[ -L "$old" ]
	sed -i 's#mise/config.toml$#mise/conf.d/engramma.toml#' "$SHARED/links.txt"
	git -C "$ENGRAMMA_DIR" commit -qam "Move the mise link"

	run "$SYNC" check shared --local
	[ "$status" -eq 1 ]
	[[ "$output" == *"old link ~/.config/mise/config.toml is still there"* ]]
	run "$SYNC" sync shared --dry-run
	[[ "$output" == *"would remove the old link ~/.config/mise/config.toml"* ]]
	[ -L "$old" ]

	# The old link keeps working while the new destination is not available.
	mkdir -p "${new%/*}"
	ln -s "$TEST_ROOT/elsewhere" "$new"
	run "$SYNC" sync shared --yes
	[ -L "$old" ]
	rm "$new"

	run "$SYNC" sync shared --yes
	[[ "$output" == *"old link ~/.config/mise/config.toml removed"* ]]
	[ "$(readlink "$new")" = "$SHARED/mise/config.toml" ]
	[ ! -e "$old" ] && [ ! -L "$old" ]

	echo '# mine' >"$old"
	run "$SYNC" sync shared --yes
	[ "$(cat "$old")" = '# mine' ]
	run "$SYNC" check shared --local
	[[ "$output" != *"old link"* ]]
}

@test "uses a custom configuration folder" {
	export XDG_CONFIG_HOME="$TEST_ROOT/config-elsewhere"

	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ "$(readlink "$XDG_CONFIG_HOME/mise/config.toml")" = "$SHARED/mise/config.toml" ]
}

@test "reports a file listed in links.txt that engramma does not have" {
	echo 'missing.json ${CLAUDE_HOME}/missing.json' >>"$SHARED/links.txt"

	run "$SYNC" setup --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"missing.json: listed in shared/links.txt but missing from shared/"* ]]
	[ ! -e "$ENGRAMMA_CLAUDE_HOME/missing.json" ]
}

@test "rejects a destination with an unknown placeholder" {
	echo 'claude/settings.json ${PWD}/settings.json' >"$SHARED/links.txt"

	run "$SYNC" setup --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"placeholder not allowed"* ]]
}

@test "suggests how to install a missing shared command" {
	cat >"$SHARED/requires.txt" <<'EOF'
git
missing-command                   # install with: mise install
missing-optional optional       # npm install -g example
EOF

	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"missing-command not installed"*"mise install"* ]]
	[[ "$output" == *"missing-optional missing, optional"*"npm install -g example"* ]]
}

@test "detach-all turns the shared links into independent copies" {
	"$SYNC" setup --yes >/dev/null

	run "$SYNC" detach --yes all
	[ "$status" -eq 0 ]
	[ ! -L "$ENGRAMMA_CLAUDE_HOME/settings.json" ]

	rm -rf "$ENGRAMMA_DIR"
	[ "$(cat "$ENGRAMMA_CLAUDE_HOME/settings.json")" = '{"theme": "dark"}' ]
	[ "$(cat "$CONFIG/mise/config.toml")" = '[tools]' ]
}

@test "does nothing shared when engramma has no shared folder" {
	rm -rf "$SHARED"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" != *"shared files"* ]]
}

@test "reports a command installed in more than one place" {
	mkdir -p "$TEST_ROOT/bin-a" "$TEST_ROOT/bin-b" "$TEST_ROOT/mise/shims"
	printf '#!/bin/sh\necho a\n' >"$TEST_ROOT/bin-a/tool"
	printf '#!/bin/sh\necho b\n' >"$TEST_ROOT/bin-b/tool"
	printf '#!/bin/sh\necho shim\n' >"$TEST_ROOT/mise/shims/single"
	printf '#!/bin/sh\necho single\n' >"$TEST_ROOT/bin-a/single"
	chmod +x "$TEST_ROOT"/bin-*/* "$TEST_ROOT/mise/shims/single"
	printf 'tool\nsingle\n' >"$SHARED/requires.txt"

	PATH="$TEST_ROOT/bin-a:$TEST_ROOT/bin-b:$TEST_ROOT/mise/shims:$TEST_ROOT/bin-a:$PATH" run "$SYNC" check
	[[ "$output" == *"tool: 2 installations found"*"$TEST_ROOT/bin-a/tool"*"$TEST_ROOT/bin-b/tool"* ]]
	[[ "$output" != *"single: "*"copie"* ]]
}

fake_command() {
	mkdir -p "$(dirname "$1")"
	printf '#!/bin/sh\n' >"$1"
	chmod +x "$1"
}

@test "lists the next steps in order, grouping commands installed the same way" {
	cat >"$SHARED/requires.txt" <<'EOF2'
git
missing-installer   # curl https://example.test/install | sh
missing-one         # mise install
missing-two         # mise install
missing-no-hint
EOF2

	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"other commands"*"1. curl https://example.test/install | sh (install missing-installer)"*"2. mise install (install missing-one, missing-two)"*"3. install missing-no-hint"* ]]
}

@test "suggests to keep the copy installed with mise and to remove the others" {
	fake_command "$HOME/.local/bin/tool"
	fake_command "$HOME/.local/share/mise/installs/tool/1/bin/tool"
	fake_command "$HOME/node/lib/node_modules/@scope/tool/bin/tool.js"
	mkdir -p "$HOME/node/bin"
	ln -s ../lib/node_modules/@scope/tool/bin/tool.js "$HOME/node/bin/tool"
	echo 'tool # mise install' >"$SHARED/requires.txt"

	PATH="$HOME/.local/bin:$HOME/.local/share/mise/installs/tool/1/bin:$HOME/node/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"tool: 3 installations found; the expected one is not the first detected"* ]]
	[[ "$output" == *"~/.local/share/mise/installs/tool/1/bin/tool expected copy"* ]]
	[[ "$output" == *"optional, remove the extra copy of tool: rm ~/.local/bin/tool"*"~/node/bin/npm uninstall -g @scope/tool"* ]]
}

@test "suggests to point git to the copy that stays" {
	fake_command "$TEST_ROOT/bin-a/tool"
	fake_command "$TEST_ROOT/bin-b/tool"
	echo 'tool' >"$SHARED/requires.txt"
	git config --global credential.https://example.test.helper "!$TEST_ROOT/bin-b/tool auth git-credential"

	PATH="$TEST_ROOT/bin-a:$TEST_ROOT/bin-b:$PATH" run "$SYNC" check
	[[ "$output" == *"git config --global --replace-all credential.https://example.test.helper '!tool auth git-credential' '$TEST_ROOT/bin-b/tool'"* ]]
}

@test "reports the hooks of the Claude Code settings that do not exist" {
	fake_command "$TEST_ROOT/bin/tool"
	echo 'tool # curl https://example.test/tool | sh' >"$SHARED/requires.txt"
	cat >"$SHARED/claude/settings.json" <<'EOF2'
{"hooks": {"Stop": [{"hooks": [
  {"type": "command", "command": "~/.claude/hooks/tool-hook.sh"},
  {"type": "command", "command": "\"$HOME/.claude/hooks/unknown.mjs\""},
  {"type": "command", "command": "~/.claude/hooks/present.sh"}
]}]}}
EOF2
	fake_command "$HOME/.claude/hooks/present.sh"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"Claude Code hook to ~/.claude/hooks/tool-hook.sh: file does not exist, tool installs it"* ]]
	[[ "$output" == *"reinstall the hooks of tool: curl https://example.test/tool | sh"* ]]
	[[ "$output" == *"Claude Code hook to ~/.claude/hooks/unknown.mjs: file does not exist, every event will fail"* ]]
	[[ "$output" != *"present.sh"* ]]
}

@test "reports a shell that does not activate mise" {
	rm "$HOME/.zshrc"
	"$SYNC" setup --yes >/dev/null || true

	SHELL=/bin/zsh PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"mise not activated in ~/.zshrc"* ]]
	[[ "$output" == *"eval \"\$($ENGRAMMA_MISE activate zsh)\"' >> ~/.zshrc"* ]]

	echo 'eval "$(~/.local/bin/mise activate zsh)"' >"$HOME/.zshrc"
	SHELL=/bin/zsh PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 0 ]
}

@test "recognises a mise activation written with a quoted path or without a shell and ignores a commented one" {
	"$SYNC" setup --yes >/dev/null || true

	# shellcheck disable=SC2016 # the line is written as the user writes it
	echo '# eval "$(mise activate zsh)"' >"$HOME/.zshrc"
	SHELL=/bin/zsh PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"mise not activated in ~/.zshrc"* ]]

	# shellcheck disable=SC2016
	echo 'eval "$("$HOME/.local/bin/mise" activate zsh)"' >"$HOME/.zshrc"
	SHELL=/bin/zsh PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 0 ]
	[[ "$output" != *"mise not activated"* ]]

	# shellcheck disable=SC2016 # mise infers the shell from SHELL
	echo 'eval "$(mise activate)"' >"$HOME/.zshrc"
	SHELL=/bin/zsh PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 0 ]
	[[ "$output" != *"mise not activated"* ]]
}

@test "counts the copy installed under the Ubuntu name as a copy of the same program" {
	fake_command "$HOME/.local/share/mise/installs/fd/1/bin/fd"
	fake_command "$TEST_ROOT/usr/bin/fdfind"
	echo 'fd # mise install' >"$SHARED/requires.txt"

	# System installations may add more copies; the fake must still be identified.
	PATH="$HOME/.local/share/mise/installs/fd/1/bin:$TEST_ROOT/usr/bin:/usr/bin:/bin" run "$SYNC" check
	[[ "$output" == *"fd: "*"installations found; the expected one is the first detected"* ]]
	[[ "$output" == *"$TEST_ROOT/usr/bin/fdfind other copy"* ]]
}

@test "reports a shell that does not run the zoxide init" {
	fake_command "$TEST_ROOT/bin/zoxide"
	echo 'zoxide' >"$SHARED/requires.txt"
	"$SYNC" setup --yes >/dev/null || true

	SHELL=/bin/zsh PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"zoxide not activated in ~/.zshrc"* ]]
	[[ "$output" == *"echo 'eval \"\$(zoxide init zsh)\"' >> ~/.zshrc"* ]]

	echo 'eval "$(zoxide init zsh)"' >>"$HOME/.zshrc"
	SHELL=/bin/zsh PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 0 ]
}

@test "recognises a zoxide init written with a quoted path" {
	fake_command "$TEST_ROOT/bin/zoxide"
	echo 'zoxide' >"$SHARED/requires.txt"
	"$SYNC" setup --yes >/dev/null || true

	# shellcheck disable=SC2016 # the line is written as the user writes it
	echo 'eval "$("$HOME/.local/bin/zoxide" init zsh)"' >>"$HOME/.zshrc"
	SHELL=/bin/zsh PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[[ "$output" != *"zoxide not activated"* ]]
}

@test "turns off the Codex shell snapshot and makes Codex read the CLAUDE.md of the repos" {
	mkdir -p "$TEST_ROOT/bin"
	cat >"$TEST_ROOT/bin/codex" <<'EOF2'
#!/bin/sh
if [ "$1 $2 $3" = "features disable shell_snapshot" ]; then
	printf '[features]\nshell_snapshot = false\n' >>"$HOME/.codex/config.toml"
fi
exit 0
EOF2
	chmod +x "$TEST_ROOT/bin/codex"
	echo 'codex' >"$SHARED/requires.txt"
	mkdir -p "$HOME/.codex"
	printf "model = 'example'\n\n[tui]\ntheme = 'dark'\n" >"$HOME/.codex/config.toml"
	chmod 640 "$HOME/.codex/config.toml"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"shell_snapshot is on"* ]]
	[[ "$output" == *"project_doc_fallback_filenames is missing"* ]]
	[ "$(PATH="$TEST_ROOT/bin:$PATH" solution "shell_snapshot is on")" = "sync eng sync shared" ]
	[ "$(PATH="$TEST_ROOT/bin:$PATH" solution "project_doc_fallback_filenames is missing")" = "sync eng sync shared" ]

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ "$(sed -n 3p "$HOME/.codex/config.toml")" = 'project_doc_fallback_filenames = ["CLAUDE.md"]' ]
	[ "$(sed -n 5p "$HOME/.codex/config.toml")" = '[tui]' ]
	[ "$(stat -c %a "$HOME/.codex/config.toml")" = 640 ]
	grep -qx 'shell_snapshot = false' "$HOME/.codex/config.toml"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 0 ]
}

@test "registers a new marketplace before installing its plugin, keeping autoUpdate" {
	mkdir -p "$TEST_ROOT/bin"
	cat >"$TEST_ROOT/bin/claude" <<'EOF2'
#!/bin/sh
added="$TEST_ROOT/added"
case "$*" in
	"plugin list --json") echo '[]' ;;
	"plugin marketplace list --json") [ -f "$added" ] && echo '[{"name": "team"}]' || echo '[]' ;;
	"plugin marketplace add git@example.com:team/plugins.git")
		touch "$added"
		printf '{"enabledPlugins": {"plugin@team": true}, "extraKnownMarketplaces": {"team": {"source": {"source": "git", "url": "git@example.com:team/plugins.git"}}}}\n' >"$HOME/.claude/settings.json" ;;
	"plugin install plugin@team") [ -f "$added" ] || { echo 'Plugin "plugin" not found in marketplace "team"'; exit 1; } ;;
esac
exit 0
EOF2
	chmod +x "$TEST_ROOT/bin/claude"
	echo 'claude' >"$SHARED/requires.txt"
	printf '{"enabledPlugins": {"plugin@team": true}, "extraKnownMarketplaces": {"team": {"source": {"source": "git", "url": "git@example.com:team/plugins.git"}, "autoUpdate": true}}}\n' >"$SHARED/claude/settings.json"

	TEST_ROOT="$TEST_ROOT" PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ ! -e "$TEST_ROOT/added" ]

	chmod 640 "$SHARED/claude/settings.json"
	TEST_ROOT="$TEST_ROOT" PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" sync --yes shared
	[ -L "$HOME/.claude/settings.json" ]
	[ "$(stat -c %a "$SHARED/claude/settings.json")" = 640 ]
	[[ "$output" == *"marketplace team registered in Claude Code"* ]]
	[[ "$output" == *"plugin@team installed"* ]]
	"$PYTHON" -c 'import json, sys; sys.exit(0 if json.load(open(sys.argv[1]))["extraKnownMarketplaces"]["team"].get("autoUpdate") is True else 1)' "$HOME/.claude/settings.json"
}

@test "reports a declared marketplace not registered, and one without automatic update" {
	mkdir -p "$TEST_ROOT/bin"
	cat >"$TEST_ROOT/bin/claude" <<'EOF2'
#!/bin/sh
case "$*" in
	"plugin list --json") echo '[]' ;;
	"plugin marketplace list --json") echo '[{"name": "manual"}]' ;;
esac
exit 0
EOF2
	chmod +x "$TEST_ROOT/bin/claude"
	echo 'claude' >"$SHARED/requires.txt"
	printf '{"extraKnownMarketplaces": {"team": {"source": {"source": "git", "url": "git@example.com:a/b.git"}, "autoUpdate": true}, "manual": {"source": {"source": "git", "url": "git@example.com:c/d.git"}}}}\n' >"$SHARED/claude/settings.json"
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	ln -s "$SHARED/claude/settings.json" "$ENGRAMMA_CLAUDE_HOME/settings.json"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[[ "$output" == *"marketplace team declared in settings.json but not registered in Claude Code"* ]]
	[[ "$output" == *"marketplace manual: automatic update off"* ]]
	[ "$(PATH="$TEST_ROOT/bin:$PATH" solution "marketplace team declared")" = "sync eng sync shared" ]
}

@test "check offers a sync only for the plugins a sync can install" {
	fake_command "$TEST_ROOT/bin/claude"
	cat >"$TEST_ROOT/bin/codex" <<'EOF2'
#!/bin/sh
case "$*" in
	*"marketplace list --json") echo '{"marketplaces": [{"name": "known"}]}' ;;
	*"list"*"--json"*) echo '{"installed": [], "available": []}' ;;
esac
exit 0
EOF2
	chmod +x "$TEST_ROOT/bin/codex"
	export PATH="$TEST_ROOT/bin:$PATH"
	printf 'claude\ncodex\n' >"$SHARED/requires.txt"
	echo '{"extraKnownMarketplaces": {"team": {"source": {"url": "git@example.com:a/b.git"}}, "lost": {}}, "enabledPlugins": {"one@team": true, "two@lost": true}}' >"$SHARED/claude/settings.json"
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	ln -s "$SHARED/claude/settings.json" "$ENGRAMMA_CLAUDE_HOME/settings.json"
	mkdir -p "$SHARED/codex"
	printf 'plugin a@known\nplugin b@added git@example.com:a/b.git\nplugin c@lost\nplugin d@lost\n' >"$SHARED/codex/plugins.txt"

	[ "$(solution "marketplace team declared")" = "sync eng sync shared" ]
	[ "$(solution "one@team: enabled")" = "sync eng sync shared" ]
	[ "$(solution "marketplace lost declared")" = "None None" ]
	[ "$(solution "two@lost: enabled")" = "None None" ]
	[ "$(solution "a@known not installed in Codex")" = "sync eng sync shared" ]
	[ "$(solution "marketplace added not registered in Codex")" = "sync eng sync shared" ]
	[ "$(solution "marketplace lost not registered in Codex")" = "None None" ]
	[ "$(solution "d@lost not installed in Codex")" = "None None" ]
	run "$SYNC" check shared
	[[ "$output" != *"eng setup"* ]]
}

@test "removes the Codex link of a skill removed from engramma" {
	mkdir -p "$TEST_ROOT/bin" "$HOME/.codex" "$HOME/.agents/skills"
	printf '#!/bin/sh\nexit 0\n' >"$TEST_ROOT/bin/codex"
	chmod +x "$TEST_ROOT/bin/codex"
	echo 'codex' >"$SHARED/requires.txt"
	ln -s "$ENGRAMMA_DIR/skills/old" "$HOME/.agents/skills/old"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	[[ "$output" == *"skill old (~/.agents): is no longer in engramma, symlink removed"* ]]
	[ ! -L "$HOME/.agents/skills/old" ]
}

@test "writes the Codex instructions from the shared rules and boost" {
	fake_command "$TEST_ROOT/bin/codex"
	echo 'codex' >"$SHARED/requires.txt"
	echo 'boost' >"$SHARED/integrations.txt"
	echo '# General rules' >"$SHARED/claude/CLAUDE.md"
	echo 'claude/CLAUDE.md ${CLAUDE_HOME}/CLAUDE.md' >>"$SHARED/links.txt"
	mkdir -p "$HOME/.codex"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$HOME/.codex/config.toml"
	printf '# Boost\n\n## Rule\n\nAlways pipe: (cmd) | boost\n\n## Meta commands\n\nboost report\n' >"$HOME/.codex/BOOST.md"
	echo '@BOOST.md' >"$HOME/.codex/AGENTS.md"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"shared AGENTS.md"*"out of date with the shared rules"* ]]
	[ "$(PATH="$TEST_ROOT/bin:$PATH" solution "out of date with the shared rules")" = "sync eng sync shared" ]
	[ "$(cat "$HOME/.codex/AGENTS.md")" = '@BOOST.md' ]

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	grep -q '^# General rules' "$HOME/.codex/AGENTS.md"
	grep -q '^boost report' "$HOME/.codex/AGENTS.md"
	grep -q 'do not add `| boost`' "$HOME/.codex/AGENTS.md"
	refute grep -q 'Always pipe' "$HOME/.codex/AGENTS.md"

	echo '# Updated rules' >"$SHARED/claude/CLAUDE.md"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	grep -q '^# Updated rules' "$HOME/.codex/AGENTS.md"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 0 ]
}

@test "leaves boost out of the Codex instructions when it is not an active integration" {
	fake_command "$TEST_ROOT/bin/codex"
	echo 'codex' >"$SHARED/requires.txt"
	echo '# General rules' >"$SHARED/claude/CLAUDE.md"
	echo 'claude/CLAUDE.md ${CLAUDE_HOME}/CLAUDE.md' >>"$SHARED/links.txt"
	mkdir -p "$HOME/.codex"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$HOME/.codex/config.toml"
	printf '# Boost\n\nboost report\n' >"$HOME/.codex/BOOST.md"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	grep -q '^# General rules' "$HOME/.codex/AGENTS.md"
	refute grep -q 'boost' "$HOME/.codex/AGENTS.md"
}

@test "regenerates Codex instructions written by the Italian versions of the program" {
	fake_command "$TEST_ROOT/bin/codex"
	echo 'codex' >"$SHARED/requires.txt"
	echo '# General rules' >"$SHARED/claude/CLAUDE.md"
	echo 'claude/CLAUDE.md ${CLAUDE_HOME}/CLAUDE.md' >>"$SHARED/links.txt"
	mkdir -p "$HOME/.codex"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$HOME/.codex/config.toml"
	printf '<!-- Scritto da engramma da ~/archive/CLAUDE.md: non modificare qui. -->\n\n# Old rules\n' >"$HOME/.codex/AGENTS.md"
	chmod 640 "$HOME/.codex/AGENTS.md"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[[ "$output" != *"written by hand"* ]]
	grep -q '^# General rules' "$HOME/.codex/AGENTS.md"
	[ "$(stat -c %a "$HOME/.codex/AGENTS.md")" = 640 ]
	refute grep -q 'Old rules' "$HOME/.codex/AGENTS.md"
}

# A fake codex that records its calls. Marketplace "team" holds plugin@team,
# installed; the unfiltered plugin list never answers, like a remote catalog.
fake_codex_plugins() {
	mkdir -p "$TEST_ROOT/bin" "$HOME/.codex"
	cat >"$TEST_ROOT/bin/codex" <<'EOF2'
#!/bin/sh
echo "$*" >>"$TEST_ROOT/codex-calls"
case "$*" in
	"plugin marketplace list --json") [ -e "$TEST_ROOT/codex-down" ] && exit 1; echo '{"marketplaces": [{"name": "team"}]}' ;;
	"plugin list --json -m team")
		[ ! -e "$TEST_ROOT/list-down" ] || exit 1
		[ ! -e "$TEST_ROOT/list-partial" ] || { echo '{"available": []}'; exit 0; }
		echo '{"installed": [{"pluginId": "plugin@team", "installed": true}], "available": []}' ;;
	"plugin list --json") sleep 30 ;;
esac
exit 0
EOF2
	chmod +x "$TEST_ROOT/bin/codex"
	echo 'codex' >"$SHARED/requires.txt"
	mkdir -p "$SHARED/codex"
	echo 'plugin plugin@team git@example.com:team/plugins.git' >"$SHARED/codex/plugins.txt"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$HOME/.codex/config.toml"
}

@test "reads the Codex plugins per declared marketplace and installs nothing already there" {
	fake_codex_plugins

	TEST_ROOT="$TEST_ROOT" PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[[ "$output" != *"not installed in Codex"* ]]
	TEST_ROOT="$TEST_ROOT" PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	[[ "$output" != *"codex plugin add"* ]]
	refute grep -qx 'plugin list --json' "$TEST_ROOT/codex-calls"
	refute grep -q '^plugin add' "$TEST_ROOT/codex-calls"

	echo 'plugin other@team git@example.com:team/plugins.git' >>"$SHARED/codex/plugins.txt"
	TEST_ROOT="$TEST_ROOT" PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	grep -qx 'plugin add other@team' "$TEST_ROOT/codex-calls"
	refute grep -qx 'plugin add plugin@team' "$TEST_ROOT/codex-calls"
}

@test "an unreadable Codex plugin state is reported as unknown and installs nothing" {
	fake_codex_plugins
	touch "$TEST_ROOT/codex-down"

	TEST_ROOT="$TEST_ROOT" PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	[[ "$output" == *"Codex plugins not checked"* ]]
	[[ "$output" != *"not installed in Codex"* ]]
	refute grep -q '^plugin add\|^plugin marketplace add' "$TEST_ROOT/codex-calls"
}

@test "a marketplace followed by a failed or incomplete plugin list installs nothing" {
	fake_codex_plugins
	for failure in list-down list-partial; do
		touch "$TEST_ROOT/$failure"
		TEST_ROOT="$TEST_ROOT" PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
		[[ "$output" == *"Codex plugins not checked"* ]]
		refute grep -q '^plugin add\|^plugin marketplace add' "$TEST_ROOT/codex-calls"
		rm "$TEST_ROOT/$failure"
	done
}

@test "in a terminal setup runs the command of a missing Codex skill only after confirmation" {
	fake_command "$TEST_ROOT/bin/codex"
	echo 'codex' >"$SHARED/requires.txt"
	mkdir -p "$SHARED/codex" "$HOME/.codex"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$HOME/.codex/config.toml"
	# shellcheck disable=SC2016 # expanded when the command runs
	echo 'skill sample  # mkdir -p "$HOME/.agents/skills/sample"  ## then restart Codex' >"$SHARED/codex/plugins.txt"

	PATH="$TEST_ROOT/bin:$PATH" run_in_terminal 120 'y\nn\n' "$SYNC" sync shared
	[[ "$output" == *'Run: mkdir -p "$HOME/.agents/skills/sample" ?'* ]]
	[ ! -e "$HOME/.agents/skills/sample" ]
	[[ "$output" == *"skill sample missing in Codex"* ]]
	[[ "$output" == *"then restart Codex"* ]]

	PATH="$TEST_ROOT/bin:$PATH" run_in_terminal 120 'y\ny\n' "$SYNC" sync shared
	[ -d "$HOME/.agents/skills/sample" ]
	[[ "$output" == *"skill sample installed"* ]]
	[[ "$output" == *"then restart Codex"* ]]
}

@test "outside a terminal a missing Codex component is only suggested" {
	fake_command "$TEST_ROOT/bin/codex"
	echo 'codex' >"$SHARED/requires.txt"
	mkdir -p "$SHARED/codex" "$HOME/.codex"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$HOME/.codex/config.toml"
	echo 'path ~/.codex/component  # touch ~/.codex/component  ## approve its hook' >"$SHARED/codex/plugins.txt"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	[ ! -e "$HOME/.codex/component" ]
	[[ "$output" == *"touch ~/.codex/component · approve its hook"* ]]
}

@test "never replaces Codex instructions written by hand" {
	fake_command "$TEST_ROOT/bin/codex"
	echo 'codex' >"$SHARED/requires.txt"
	echo '# Rules' >"$SHARED/claude/CLAUDE.md"
	echo 'claude/CLAUDE.md ${CLAUDE_HOME}/CLAUDE.md' >>"$SHARED/links.txt"
	mkdir -p "$HOME/.codex"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$HOME/.codex/config.toml"
	echo '# My instructions' >"$HOME/.codex/AGENTS.md"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"shared AGENTS.md: ~/.codex/AGENTS.md written by hand, not overwriting it"* ]]
	[ "$(cat "$HOME/.codex/AGENTS.md")" = '# My instructions' ]
}

@test "reports code-review-graph not connected to Claude Code and Codex" {
	fake_command "$TEST_ROOT/bin/code-review-graph"
	fake_command "$TEST_ROOT/bin/codex"
	# A claude that registers nothing, never the one installed on the computer.
	fake_command "$TEST_ROOT/bin/claude"
	printf 'code-review-graph\ncodex\n' >"$SHARED/requires.txt"
	echo 'code-review-graph' >"$SHARED/integrations.txt"
	mkdir -p "$HOME/.codex"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$HOME/.codex/config.toml"
	PATH="$TEST_ROOT/bin:$PATH" "$SYNC" setup --yes >/dev/null || true

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 1 ]
	[ "$(PATH="$TEST_ROOT/bin:$PATH" solution "MCP code-review-graph not registered in Claude Code")" = "sync eng sync shared" ]
	[ "$(PATH="$TEST_ROOT/bin:$PATH" solution "MCP code-review-graph not registered in Codex")" = "sync eng sync shared" ]

	echo '{"mcpServers": {"code-review-graph": {}}}' >"$HOME/.claude.json"
	printf '[mcp_servers.code-review-graph]\n' >>"$HOME/.codex/config.toml"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"missing its command"* ]]
}

@test "setup registers the code-review-graph MCP in Claude Code" {
	fake_command "$TEST_ROOT/bin/code-review-graph"
	printf '#!/bin/sh\necho "$*" >>"%s/claude.log"\n' "$TEST_ROOT" >"$TEST_ROOT/bin/claude"
	chmod +x "$TEST_ROOT/bin/claude"
	echo 'claude' >"$SHARED/requires.txt"
	echo 'code-review-graph' >"$SHARED/integrations.txt"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --dry-run
	[[ "$output" == *"MCP code-review-graph: would register it in Claude Code"* ]]
	refute grep -qs 'mcp add' "$TEST_ROOT/claude.log"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes
	[[ "$output" == *"MCP code-review-graph registered in Claude Code"* ]]
	grep -q "mcp add -s user code-review-graph -- $TEST_ROOT/bin/code-review-graph serve --auto-watch" "$TEST_ROOT/claude.log"
}

# Equal JSON once the folders allowed on this computer only are left out.
same_settings_but_local_folders() {
	"$PYTHON" -c '
import json, sys
def strip(path):
    data = json.load(open(path))
    data.get("permissions", {}).pop("additionalDirectories", None)
    if data.get("permissions") == {}:
        del data["permissions"]
    return data
sys.exit(0 if strip(sys.argv[1]) == strip(sys.argv[2]) else 1)' "$1" "$2"
}

use_merged_settings() {
	cat >"$SHARED/links.txt" <<'EOF2'
claude/settings.json  ${CLAUDE_HOME}/settings.json  merge
EOF2
}

json_value() {
	"$PYTHON" -c 'import json, sys; data = json.load(open(sys.argv[1])); print(json.dumps(eval("data" + sys.argv[2])))' "$1" "$2"
}

@test "merges the Claude settings in both directions instead of linking them" {
	use_merged_settings
	echo '{"theme": "dark", "enabledPlugins": {"a@m": true}}' >"$SHARED/claude/settings.json"
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	echo '{"theme": "dark", "enabledPlugins": {"b@m": true}, "effortLevel": "high"}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"

	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"enabledPlugins.a@m ← engramma, to apply"* ]]
	[[ "$output" == *"enabledPlugins.b@m -> engramma, to adopt"* ]]
	[ "$(solution "enabledPlugins.a@m")" = "sync eng sync shared" ]
	[ "$(solution "enabledPlugins.b@m")" = "sync eng sync shared" ]

	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ ! -L "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
	for file in "$SHARED/claude/settings.json" "$ENGRAMMA_CLAUDE_HOME/settings.json"; do
		[ "$(json_value "$file" '["enabledPlugins"]')" = '{"a@m": true, "b@m": true}' ] ||
			[ "$(json_value "$file" '["enabledPlugins"]')" = '{"b@m": true, "a@m": true}' ]
		[ "$(json_value "$file" '["effortLevel"]')" = '"high"' ]
	done

	run "$SYNC" check
	[ "$status" -eq 0 ]

	# A change made on this computer goes into engramma, one made in engramma comes here.
	"$PYTHON" -c 'import json, sys; p = sys.argv[1]; d = json.load(open(p)); d["theme"] = "light"; json.dump(d, open(p, "w"))' "$ENGRAMMA_CLAUDE_HOME/settings.json"
	"$PYTHON" -c 'import json, sys; p = sys.argv[1]; d = json.load(open(p)); del d["enabledPlugins"]["a@m"]; json.dump(d, open(p, "w"))' "$SHARED/claude/settings.json"
	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ "$(json_value "$SHARED/claude/settings.json" '["theme"]')" = '"light"' ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["enabledPlugins"]')" = '{"b@m": true}' ]
}

@test "leaves a setting changed on both sides as it is and says how to choose" {
	use_merged_settings
	echo '{"theme": "dark"}' >"$SHARED/claude/settings.json"
	"$SYNC" setup --yes >/dev/null
	echo '{"theme": "light"}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	echo '{"theme": "blue"}' >"$SHARED/claude/settings.json"

	run "$SYNC" setup --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"theme: conflict, changed on both sides"* ]]
	[ "$(solution "theme: conflict")" = "conflicts eng conflicts shared" ]
	run "$SYNC" conflicts shared
	[ "$status" -eq 1 ]
	[[ "$output" == *"1 setting in shared"*".claude/settings.json:theme"*"--keep archive|computer"* ]]
	[[ "$output" != *light* && "$output" != *blue* ]]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["theme"]')" = '"light"' ]
	[ "$(json_value "$SHARED/claude/settings.json" '["theme"]')" = '"blue"' ]
}

@test "replaces an old link to the Claude settings with a merged copy" {
	use_merged_settings
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	ln -s "$SHARED/claude/settings.json" "$ENGRAMMA_CLAUDE_HOME/settings.json"

	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"is still a symlink"* ]]
	[ "$(solution "is still a symlink")" = "sync eng sync shared" ]

	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ ! -L "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
	same_settings_but_local_folders "$SHARED/claude/settings.json" "$ENGRAMMA_CLAUDE_HOME/settings.json"

	run "$SYNC" check
	[ "$status" -eq 0 ]
}

@test "the session start merges the Claude settings and says what changed" {
	use_merged_settings
	echo '{"theme": "dark", "enabledPlugins": {}}' >"$SHARED/claude/settings.json"
	"$SYNC" setup --yes >/dev/null
	echo '{"theme": "dark", "enabledPlugins": {"new@m": true}}' >"$SHARED/claude/settings.json"

	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[[ "$output" == *"settings brought from engramma to this computer: enabledPlugins.new@m"* ]]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["enabledPlugins"]')" = '{"new@m": true}' ]

	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[[ "$output" != *"settings"* ]]
}

@test "in a terminal the question about a conflict is shown and the answer applied" {
	command -v script >/dev/null || skip "script not installed"
	use_merged_settings
	echo '{"theme": "dark"}' >"$SHARED/claude/settings.json"
	"$SYNC" setup --yes >/dev/null
	echo '{"theme": "light"}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	echo '{"theme": "blue"}' >"$SHARED/claude/settings.json"

	run bash -c 'printf "y\ne\n" | script -qec "\"$SYNC\" sync shared" /dev/null'
	[[ "$output" == *"theme"*"changed on both sides"* ]]
	[[ "$output" == *"keep [c] this computer · [e] engramma · [s] skip?"* ]]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["theme"]')" = '"blue"' ]
	[ "$(json_value "$SHARED/claude/settings.json" '["theme"]')" = '"blue"' ]
	[ "$(json_value "$(find "$XDG_STATE_HOME/engramma/backup" -name computer -type f)" '["theme"]')" = '"light"' ]
}

# Two keys changed on both sides, one only in the archive.
conflicting_settings() {
	use_merged_settings
	echo '{"theme": "dark", "env": {"TOKEN": "old"}}' >"$SHARED/claude/settings.json"
	"$SYNC" setup --yes >/dev/null
	echo '{"theme": "light", "env": {"TOKEN": "secret-here"}}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	echo '{"theme": "blue", "env": {"TOKEN": "secret-there"}, "model": "opus"}' >"$SHARED/claude/settings.json"
}

@test "conflicts keeps one side for every conflicting key of a merged file" {
	conflicting_settings
	run "$SYNC" conflicts shared --keep computer "$ENGRAMMA_CLAUDE_HOME/settings.json"
	[ "$status" -eq 0 ]
	[[ "$output" == *"Kept the version from this computer"*"Both originals are in"* ]]
	for file in "$SHARED/claude/settings.json" "$ENGRAMMA_CLAUDE_HOME/settings.json"; do
		[ "$(json_value "$file" '["theme"]')" = '"light"' ]
		[ "$(json_value "$file" '["env"]["TOKEN"]')" = '"secret-here"' ]
		[ "$(json_value "$file" '["model"]')" = '"opus"' ]
	done
	local saved
	saved="$(find "$XDG_STATE_HOME/engramma/backup" -name archive -type f)"
	[ "$(json_value "$saved" '["theme"]')" = '"blue"' ]
	[ "$(stat -c %a "$saved")" = 600 ]
	[ -z "$(solution "settings.json")" ]
	run "$SYNC" conflicts shared
	[ "$status" -eq 0 ]
	[[ "$output" == *"No conflicts in shared"* ]]
}

@test "conflicts keeps one key of a merged file and leaves the others" {
	conflicting_settings
	run "$SYNC" conflicts shared --keep archive "$ENGRAMMA_CLAUDE_HOME/settings.json:env.TOKEN"
	[ "$status" -eq 0 ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["env"]["TOKEN"]')" = '"secret-there"' ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["theme"]')" = '"light"' ]
	[ "$(json_value "$SHARED/claude/settings.json" '["theme"]')" = '"blue"' ]
	run "$SYNC" conflicts shared
	[ "$status" -eq 1 ]
	[[ "$output" == *"1 setting in shared"*"settings.json:theme"* && "$output" != *TOKEN* ]]
	run "$SYNC" conflicts shared --keep archive "$ENGRAMMA_CLAUDE_HOME/settings.json:missing"
	[ "$status" -eq 1 ]
	[[ "$output" == *"has no conflict in shared"* ]]
}

@test "in a terminal conflicts shows both values of a key and asks which one to keep" {
	conflicting_settings
	run_in_terminal 120 'a\n\n' '"$SYNC" --color never conflicts shared'
	[[ "$output" == *"settings.json:theme"*'- "blue"'*'+ "light"'*"Keep [a]rchive, [c]omputer or [Enter] skip?"*"Original copies saved"*"env.TOKEN"* ]]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["theme"]')" = '"blue"' ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["env"]["TOKEN"]')" = '"secret-here"' ]
}

@test "values of conflicting settings stay out of JSON and logs" {
	conflicting_settings
	run "$SYNC" check shared --json
	[[ "$output" == *"env.TOKEN: conflict"* && "$output" != *secret-* ]]
	run "$SYNC" sync shared --yes
	[ "$status" -eq 1 ]
	"$SYNC" conflicts shared --keep archive "$ENGRAMMA_CLAUDE_HOME/settings.json"
	refute grep -rq secret- "$XDG_STATE_HOME/engramma/logs"
}

@test "conflicts leaves settings inside a Git directory alone" {
	git init -q "$HOME/project"
	echo 'claude/settings.json ${HOME}/project/.git/settings.json merge' >"$SHARED/links.txt"
	echo '{"theme": "blue"}' >"$SHARED/claude/settings.json"
	echo '{"theme": "light"}' >"$HOME/project/.git/settings.json"
	run "$SYNC" conflicts shared --keep archive "$HOME/project/.git/settings.json"
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot replace a team file"* ]]
	[ "$(cat "$HOME/project/.git/settings.json")" = '{"theme": "light"}' ]
}

@test "a merge write failure reaches setup and the session hook and can be retried" {
	use_merged_settings
	local base="$XDG_STATE_HOME/engramma/merge"
	mkdir -p "${base%/*}"
	echo blocked >"$base"
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	echo '{"theme": "dark", "local": true}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"

	run "$SYNC" setup --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"settings merge failed"* ]]
	[[ "$output" != *"local -> engramma"* ]]
	[ "$(cat "$SHARED/claude/settings.json")" = '{"theme": "dark"}' ]

	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[[ "$output" == *"settings merge failed"* ]]
	[[ "$output" != *"settings changed on this computer copied"* ]]
	[ "$(cat "$base")" = blocked ]

	mv "$base" "$base.old"
	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ "$(json_value "$SHARED/claude/settings.json" '["local"]')" = true ]
}

@test "a failed old settings link conversion preserves the link" {
	use_merged_settings
	local base="$XDG_STATE_HOME/engramma/merge"
	mkdir -p "${base%/*}" "$ENGRAMMA_CLAUDE_HOME"
	echo blocked >"$base"
	ln -s "$SHARED/claude/settings.json" "$ENGRAMMA_CLAUDE_HOME/settings.json"

	run "$SYNC" setup --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"settings conversion failed"* ]]
	[ "$(readlink "$ENGRAMMA_CLAUDE_HOME/settings.json")" = "$SHARED/claude/settings.json" ]

	mv "$base" "$base.old"
	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ ! -L "$ENGRAMMA_CLAUDE_HOME/settings.json" ]
	same_settings_but_local_folders "$SHARED/claude/settings.json" "$ENGRAMMA_CLAUDE_HOME/settings.json"
}

@test "alternating archives preserves settings and isolates merge bases by destination" {
	use_merged_settings
	"$SYNC" setup --yes >/dev/null
	local other="$TEST_ROOT/other"
	mkdir -p "$other/workspaces" "$other/shared/claude"
	cp "$SHARED/links.txt" "$other/shared/links.txt"
	echo '{"theme": "blue"}' >"$other/shared/claude/settings.json"

	ENGRAMMA_DIR="$other" run "$SYNC" setup --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"settings already managed from another source"* ]]
	[ "$(json_value "$other/shared/claude/settings.json" '["theme"]')" = '"blue"' ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["theme"]')" = '"dark"' ]

	ENGRAMMA_DIR="$other" ENGRAMMA_CLAUDE_HOME="$HOME/.claude-other" run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ "$(json_value "$HOME/.claude-other/settings.json" '["theme"]')" = '"blue"' ]
	echo '{"theme": "light"}' >"$SHARED/claude/settings.json"
	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["theme"]')" = '"light"' ]
	[ "$(json_value "$other/shared/claude/settings.json" '["theme"]')" = '"blue"' ]
}

@test "an ambiguous legacy merge base preserves both copies" {
	use_merged_settings
	local base="$XDG_STATE_HOME/engramma/global/claude/settings.json"
	mkdir -p "${base%/*}" "$ENGRAMMA_CLAUDE_HOME"
	echo '{"theme": "original"}' >"$base"
	echo '{"theme": "local"}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"

	run "$SYNC" setup --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"previous base without a verifiable source"* ]]
	[ "$(json_value "$base" '["theme"]')" = '"original"' ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["theme"]')" = '"local"' ]
	[ "$(json_value "$SHARED/claude/settings.json" '["theme"]')" = '"dark"' ]

	cp "$SHARED/claude/settings.json" "$ENGRAMMA_CLAUDE_HOME/settings.json"
	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
}

@test "merge diagnostics keep setting values out of check setup sync and verbose logs" {
	use_merged_settings
	"$SYNC" setup --yes >/dev/null
	local sentinel='demo-private-value-2026'
	printf '{"theme":"%s"}\n' "$sentinel" >"$SHARED/claude/settings.json"
	printf '{"theme":"local"}\n' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	for command in check setup; do
		run "$SYNC" "$command" --verbose
		[ "$status" -eq 1 ]
		[[ "$output" == *"theme: conflict"* ]]
		[[ "$output" != *"$sentinel"* ]]
		run "$SYNC" log
		[[ "$output" == *"theme: conflict"* ]]
		[[ "$output" != *"$sentinel"* ]]
	done

	run "$SYNC" sync --yes demo --verbose
	[ "$status" -eq 0 ]
	[[ "$output" != *"$sentinel"* && "$output" != *"theme: conflict"* ]]
	run "$SYNC" log
	[[ "$output" != *"$sentinel"* && "$output" != *"theme: conflict"* ]]
}

@test "an equivalent spelling of the source keeps the same settings merge base" {
	use_merged_settings
	"$SYNC" setup --yes >/dev/null

	sed -i 's|^claude/|./claude/|' "$SHARED/links.txt"
	echo '{"theme": "light"}' >"$SHARED/claude/settings.json"
	run "$SYNC" sync --yes shared
	[ "$status" -eq 0 ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["theme"]')" = '"light"' ]

	sed -i 's|^./claude/|claude/|' "$SHARED/links.txt"
	echo '{"theme": "blue"}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ "$(json_value "$SHARED/claude/settings.json" '["theme"]')" = '"blue"' ]
}

# An integration off on this computer: its hooks and files stay in engramma only.
use_integration_off_here() {
	cat >"$SHARED/links.txt" <<'EOF2'
claude/settings.json  ${CLAUDE_HOME}/settings.json  merge
tool/config.toml      ${XDG_CONFIG_HOME}/tool/config.toml  @tool
EOF2
	mkdir -p "$SHARED/tool"
	echo 'key = 1' >"$SHARED/tool/config.toml"
	printf 'tool  hooks=tool-agent-state  # install tool\nother\n' >"$SHARED/integrations.txt"
	cat >"$SHARED/claude/settings.json" <<'EOF2'
{"theme": "dark", "hooks": {"SessionStart": [
  {"hooks": [{"type": "command", "command": "notify.sh"}]},
  {"hooks": [{"type": "command", "command": "bash ~/.claude/hooks/tool-agent-state.sh"}]}
]}}
EOF2
}

@test "an integration active everywhere keeps its hooks and files on this computer" {
	use_integration_off_here
	run "$SYNC" setup --yes
	[ "$(readlink "$XDG_CONFIG_HOME/tool/config.toml")" = "$SHARED/tool/config.toml" ]
	grep -q tool-agent-state "$ENGRAMMA_CLAUDE_HOME/settings.json"
	[[ "$output" == *"tool-agent-state.sh: file does not exist"* ]]
}

@test "an integration off on this computer leaves out its hooks and files, kept in engramma" {
	use_integration_off_here
	run "$SYNC" setup --yes --integrations other
	[ "$status" -eq 0 ]
	[ ! -e "$XDG_CONFIG_HOME/tool/config.toml" ]
	refute grep -q tool-agent-state "$ENGRAMMA_CLAUDE_HOME/settings.json"
	grep -q 'notify.sh' "$ENGRAMMA_CLAUDE_HOME/settings.json"
	grep -q tool-agent-state "$SHARED/claude/settings.json"
	[[ "$output" != *"tool-agent-state"* ]]

	# A change made here reaches engramma without dropping the hooks of the other computers.
	"$PYTHON" -c 'import json, sys; p = sys.argv[1]; d = json.load(open(p)); d["theme"] = "light"; json.dump(d, open(p, "w"))' "$ENGRAMMA_CLAUDE_HOME/settings.json"
	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[ "$(json_value "$SHARED/claude/settings.json" '["theme"]')" = '"light"' ]
	grep -q tool-agent-state "$SHARED/claude/settings.json"
	refute grep -q tool-agent-state "$ENGRAMMA_CLAUDE_HOME/settings.json"

	run "$SYNC" check
	[[ "$output" != *"tool-agent-state"* ]]
}

@test "turning an integration off detaches its files and removes its hooks here" {
	use_integration_off_here
	run "$SYNC" setup --yes
	[ -L "$XDG_CONFIG_HOME/tool/config.toml" ]
	run "$SYNC" setup --yes --integrations other
	[ "$status" -eq 0 ]
	[ ! -L "$XDG_CONFIG_HOME/tool/config.toml" ]
	[ "$(cat "$XDG_CONFIG_HOME/tool/config.toml")" = 'key = 1' ]
	refute grep -q tool-agent-state "$ENGRAMMA_CLAUDE_HOME/settings.json"
	grep -q tool-agent-state "$SHARED/claude/settings.json"
}

@test "the files of an integration off here are not checked for absolute paths" {
	use_integration_off_here
	echo 'script = "/home/someone-else/tool/badges.py"' >"$SHARED/tool/config.toml"
	run "$SYNC" setup --yes
	[[ "$output" == *"/home/someone-else/tool/badges.py"* ]]
	run "$SYNC" setup --yes --integrations other
	[[ "$output" != *"/home/someone-else/tool/badges.py"* ]]
}

@test "a missing hook of an integration says which integration installs it" {
	use_merged_settings
	printf 'helper  # curl https://example.test/helper | sh\n' >"$SHARED/integrations.txt"
	cat >"$SHARED/claude/settings.json" <<'EOF2'
{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "~/.claude/hooks/helper-hook.sh"}]}]}}
EOF2
	run "$SYNC" setup --yes
	[[ "$output" == *"Claude Code hook to ~/.claude/hooks/helper-hook.sh: file does not exist, it comes with helper"* ]]
	[[ "$output" == *"install helper: curl https://example.test/helper | sh"* ]]
}

@test "a file marked later for an integration off here becomes an independent copy" {
	use_integration_off_here
	sed -i 's/  @tool$//' "$SHARED/links.txt"
	"$SYNC" setup --yes --integrations other >/dev/null
	[ -L "$XDG_CONFIG_HOME/tool/config.toml" ]

	sed -i 's#tool/config.toml$#tool/config.toml  @tool#' "$SHARED/links.txt"
	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"integration tool off on this computer, still linked in ~/.config/tool/config.toml"* ]]
	[ "$(solution "integration tool off on this computer")" = "sync eng sync shared" ]

	run "$SYNC" setup --yes
	[ ! -L "$XDG_CONFIG_HOME/tool/config.toml" ]
	[ "$(cat "$XDG_CONFIG_HOME/tool/config.toml")" = 'key = 1' ]
}

@test "a hook of an integration off here does not hide a missing hook on the same JSON line" {
	use_integration_off_here
	# Linked, not merged: the settings Claude Code reads keep the compact line.
	sed -i 's#  merge$##' "$SHARED/links.txt"
	printf '{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "bash ~/.claude/hooks/tool-agent-state.sh"}, {"type": "command", "command": "~/.claude/hooks/active-missing.sh"}]}]}}\n' >"$SHARED/claude/settings.json"
	run "$SYNC" setup --yes --integrations other
	[[ "$output" == *"Claude Code hook to ~/.claude/hooks/active-missing.sh: file does not exist"* ]]
	[[ "$output" != *"tool-agent-state"* ]]
}

@test "a missing hook matched by hooks= names its integration and how to install it" {
	use_merged_settings
	printf 'terminal  hooks=tool-agent-state  # install terminal\n' >"$SHARED/integrations.txt"
	cat >"$SHARED/claude/settings.json" <<'EOF2'
{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "bash ~/.claude/hooks/tool-agent-state.sh"}]}]}}
EOF2
	run "$SYNC" setup --yes
	[[ "$output" == *"tool-agent-state.sh: file does not exist, it comes with terminal"* ]]
	[[ "$output" == *"install terminal: install terminal"* ]]
}

@test "turning off a built-in integration without hooks= leaves out the hooks named after it" {
	use_merged_settings
	printf 'boost  # curl https://example.test/boost | sh\n' >"$SHARED/integrations.txt"
	cat >"$SHARED/claude/settings.json" <<'EOF2'
{"hooks": {"PreToolUse": [{"hooks": [{"type": "command", "command": "~/.claude/hooks/boost-hook-claude.sh"}]}]}}
EOF2
	run "$SYNC" setup --yes --integrations none
	[ "$status" -eq 0 ]
	refute grep -q boost-hook-claude "$ENGRAMMA_CLAUDE_HOME/settings.json"
	grep -q boost-hook-claude "$SHARED/claude/settings.json"
	[[ "$output" != *"boost-hook-claude"* ]]
}

@test "setup lets Claude Code read the archive on this computer only" {
	use_merged_settings
	run "$SYNC" check
	[[ "$output" != *"additionalDirectories"* ]]
	run "$SYNC" setup --yes
	[[ "$output" == *"archive folder added to Claude Code permissions.additionalDirectories"* ]]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["permissions"]["additionalDirectories"]')" = "[\"$(realpath "$ENGRAMMA_DIR")\"]" ]
	refute grep -q additionalDirectories "$SHARED/claude/settings.json"

	run "$SYNC" check
	[ "$status" -eq 0 ]
	[[ "$output" != *"not in permissions.additionalDirectories"* ]]

	run "$SYNC" setup --yes
	[[ "$output" != *"archive folder added"* ]]
}

@test "the folders allowed to Claude Code stay on their own computer in both directions" {
	use_merged_settings
	echo '{"theme": "dark", "permissions": {"additionalDirectories": ["/home/other/archive"], "allow": ["Bash(ls:*)"]}}' >"$SHARED/claude/settings.json"
	"$SYNC" setup --yes >/dev/null
	local here
	here="$(realpath "$ENGRAMMA_DIR")"
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["permissions"]')" = "{\"allow\": [\"Bash(ls:*)\"], \"additionalDirectories\": [\"$here\"]}" ]
	[ "$(json_value "$SHARED/claude/settings.json" '["permissions"]["additionalDirectories"]')" = '["/home/other/archive"]' ]

	# A folder added here and a rule changed here: the rule goes to engramma, the folder does not.
	"$PYTHON" -c 'import json, sys; p = sys.argv[1]; d = json.load(open(p)); d["permissions"]["additionalDirectories"].append("/tmp/here"); d["permissions"]["allow"] = ["Bash(ls:*)", "Bash(pwd)"]; json.dump(d, open(p, "w"))' "$ENGRAMMA_CLAUDE_HOME/settings.json"
	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[ "$(json_value "$SHARED/claude/settings.json" '["permissions"]')" = '{"additionalDirectories": ["/home/other/archive"], "allow": ["Bash(ls:*)", "Bash(pwd)"]}' ]
	[ "$(json_value "$ENGRAMMA_CLAUDE_HOME/settings.json" '["permissions"]["additionalDirectories"]')" = "[\"$here\", \"/tmp/here\"]" ]
}

@test "Codex code-review-graph bypasses project mise and verifies the MCP handshake" {
	local shim="$HOME/.local/share/mise/shims/code-review-graph"
	local tool="$TEST_ROOT/shared bin/code-review-graph"
	local file="$HOME/.codex/config.toml"
	fake_command "$TEST_ROOT/bin/codex"
	fake_command "$shim"
	fake_command "$tool"
	export PATH="${shim%/*}:$TEST_ROOT/bin:$PATH"
	export GRAPH_TOOL="$tool"
	echo 'exit 1' >>"$shim"
	cat >>"$tool" <<'SERVER'
[ "$*" = "serve --auto-watch" ] || exit 1
read -r request
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"graph","version":"1"}}}'
read -r notification
SERVER
	cat >"$ENGRAMMA_MISE" <<'MISE'
#!/bin/sh
if [ "$1" = which ]; then
	[ "$PWD" = "$HOME" ] && [ "$2" = code-review-graph ] || exit 1
	echo "$GRAPH_TOOL"
elif [ "$1" = ls ]; then
	echo '{}'
fi
MISE
	echo 'code-review-graph' >"$SHARED/integrations.txt"
	mkdir -p "$HOME/.codex" "$TEST_ROOT/project"
	cd "$TEST_ROOT/project"
	echo '[tools]' >mise.toml
	cat >"$file" <<CONFIG
project_doc_fallback_filenames = ["CLAUDE.md"]
[features]
shell_snapshot = false
[mcp_servers.code-review-graph]
command = "$shim" # keep comment
args = ["serve", "--auto-watch"]
startup_timeout_sec = 17
[mcp_servers.other]
command = "$shim"
CONFIG
	cp "$file" "$file.before"
	"$SYNC" setup --agents codex --dry-run >/dev/null
	echo codex >"$SHARED/requires.txt"
	[ "$(solution "depend on project mise trust")" = "sync eng sync shared" ]
	rm "$SHARED/requires.txt"
	run "$SYNC" setup --agents codex --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"Would register the direct"* ]]
	cmp "$file.before" "$file"
	run "$SYNC" setup --yes --agents codex
	[ "$status" -eq 0 ]
	sed "5s|$shim|$tool|" "$file.before" >"$file.expected"
	cmp "$file.expected" "$file"
	run "$SYNC" check shared
	[ "$status" -eq 0 ]
	printf '#!/bin/sh\necho invalid\n' >"$tool"
	run "$SYNC" check shared
	[ "$status" -eq 1 ]
	[[ "$output" == *"invalid JSON response"* ]]
	sed -i 's/startup_timeout_sec = 17/startup_timeout_sec = 1/' "$file"
	printf '#!/bin/sh\nsleep 30\n' >"$tool"
	run timeout 8 "$SYNC" check shared
	[ "$status" -eq 1 ]
	[[ "$output" == *"initialize timed out"* ]]
	mv "$tool" "$tool.disabled"
	run "$SYNC" check shared
	[ "$status" -eq 1 ]
	[[ "$output" == *"executable is missing"* ]]
}

@test "fresh Codex code-review-graph registration uses the direct program and preserves custom commands" {
	local shim="$HOME/.local/share/mise/shims/code-review-graph"
	local tool="$TEST_ROOT/bin/code-review-graph"
	local file="$HOME/.codex/config.toml"
	fake_command "$TEST_ROOT/bin/codex"
	fake_command "$shim"
	fake_command "$tool"
	export PATH="$TEST_ROOT/bin:$PATH"
	echo 'echo "$*" >>"$HOME/codex.log"' >>"$TEST_ROOT/bin/codex"
	echo 'code-review-graph' >"$SHARED/integrations.txt"
	mkdir -p "$HOME/.codex"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$file"
	run "$SYNC" setup --yes --agents codex
	[ "$status" -eq 0 ]
	grep -Fx "mcp add code-review-graph -- $tool serve --auto-watch" "$HOME/codex.log"
	printf '[mcp_servers."code-review-graph"]\ncommand = "/opt/custom-wrapper"\n' >>"$file"
	cp "$file" "$file.before"
	run "$SYNC" setup --yes --agents codex
	[ "$status" -eq 0 ]
	cmp "$file.before" "$file"
	[ "$(grep -c 'mcp add' "$HOME/codex.log")" -eq 1 ]
}

@test "the target is called shared and an archive with global/ stops every command but receive" {
	for command in check sync save diff detach conflicts; do
		run "$SYNC" "$command" global
		[ "$status" -eq 2 ]
		[[ "$output" == *"The shared settings are called shared"* ]]
	done
	mkdir -p "$SHARED"
	echo rules >"$SHARED/AGENTS.md"
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" mv shared global
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	run "$SYNC" check --local
	[ "$status" -eq 1 ]
	[[ "$output" == *"mv global shared"* ]]

	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/publisher"
	git -C "$TEST_ROOT/publisher" mv global shared
	git -C "$TEST_ROOT/publisher" commit -qm "Rename the shared folder"
	git -C "$TEST_ROOT/publisher" push -q
	run "$SYNC" receive
	[ "$status" -eq 0 ]
	[ -f "$SHARED/AGENTS.md" ]
	run "$SYNC" diff shared
	[ "$status" -eq 0 ]
}
