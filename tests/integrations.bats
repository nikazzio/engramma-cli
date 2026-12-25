#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	SHARED="$ENGRAMMA_DIR/shared"
	mkdir -p "$SHARED/claude" "$TEST_ROOT/bin" "$ENGRAMMA_CLAUDE_HOME" "$HOME/.codex"
	printf '#!/bin/sh\nexit 0\n' >"$TEST_ROOT/bin/boost"
	printf '#!/bin/sh\nexit 0\n' >"$TEST_ROOT/bin/codex"
	cp "$TEST_ROOT/bin/codex" "$TEST_ROOT/bin/claude"
	chmod +x "$TEST_ROOT/bin/boost" "$TEST_ROOT/bin/codex" "$TEST_ROOT/bin/claude"
	echo '{"hooks": {"PreToolUse": [{"hooks": [{"command": "~/.claude/hooks/boost-hook-claude.sh"}]}]}}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	echo '# Boost' >"$HOME/.codex/BOOST.md"
	cat >"$SHARED/integrations.txt" <<'EOF'
# <integration>   # how to install it
boost              # curl boost.example/install | sh
code-review-graph  # mise use -g code-review-graph
EOF
}

teardown() {
	teardown_sandbox
}

@test "integrations shows each active one, for the program, Claude and Codex" {
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" integrations
	[ "$status" -eq 1 ]
	[[ "$output" == *"boost"* ]]
	[[ "$output" == *"code-review-graph"*"mise use -g code-review-graph"* ]]
	[[ "$output" != *"curl boost.example"* ]]
	[[ "$output" == *"available"*"caveman"*"repomix"* ]]
}

@test "integrations is fine when every active one is in place" {
	echo boost >"$SHARED/integrations.txt"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" integrations
	[ "$status" -eq 0 ]
	[[ "$output" == *"boost"* ]]
}

@test "an integration engramma does not know is a custom one, without checks" {
	printf 'boost\nmade-up  hooks=made-up-hook  # install made-up\n' >"$SHARED/integrations.txt"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" integrations
	[ "$status" -eq 0 ]
	[[ "$output" == *"made-up"*"custom"* ]]
}

@test "setup --integrations keeps only some integrations active on this computer" {
	printf 'boost\ncode-review-graph\n' >"$SHARED/integrations.txt"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes --integrations made-up
	[ "$status" -eq 1 ]
	[[ "$output" == *"made-up: not in"* ]]
	[ ! -d "$XDG_CONFIG_HOME/engramma/integration-profiles" ]

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes --integrations boost
	[[ "$output" == *"selection saved for this computer: boost"* ]]
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" integrations
	[ "$status" -eq 0 ]
	[[ "$output" == *"code-review-graph"*"off on this computer"* ]]

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" setup --yes --integrations all
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" integrations
	[ "$status" -eq 1 ]
	[[ "$output" != *"off on this computer"* ]]
}

@test "--integrations needs a list, all or none, and only with setup" {
	run "$SYNC" setup --yes --integrations 'Bad Name'
	[ "$status" -eq 2 ]
	run "$SYNC" check --integrations boost
	[ "$status" -eq 2 ]
}

@test "without the list no integration is active, and none is checked" {
	rm "$SHARED/integrations.txt"
	printf '#!/bin/sh\nexit 0\n' >"$TEST_ROOT/bin/code-review-graph"
	chmod +x "$TEST_ROOT/bin/code-review-graph"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" integrations
	[ "$status" -eq 0 ]
	[[ "$output" == *"no active integrations"* ]]
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check shared
	[[ "$output" != *"MCP code-review-graph"* ]]
}

@test "integration markers line up with headers" {
	echo boost >"$SHARED/integrations.txt"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" integrations
	[ "$status" -eq 0 ]
	local columns
	columns="$(printf '   %-20s ' 'boost')"
	[[ "$output" == *"${columns}*          *        *"* ]]
}

@test "plugin integrations require an enabled plugin in Claude settings" {
	printf 'caveman\nrepomix\n' >"$SHARED/integrations.txt"
	mkdir -p "$HOME/.codex/caveman" "$HOME/.codex/skills/repomix-explorer"
	echo '{"enabledPlugins":{"caveman@example":false,"tools@repomix":false}}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" integrations
	[ "$status" -eq 1 ]
	echo '{"enabledPlugins":{"caveman@example":true,"tools@repomix":true}}' >"$ENGRAMMA_CLAUDE_HOME/settings.json"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" integrations
	[ "$status" -eq 0 ]
}

@test "Claude integrations are inapplicable when its command is absent" {
	printf 'repomix\n' >"$SHARED/integrations.txt"
	mkdir -p "$TEST_ROOT/without-claude"
	ln -s "$(command -v sha256sum)" "$TEST_ROOT/without-claude/sha256sum"
	PATH="$TEST_ROOT/without-claude" ENGRAMMA_ICONS=unicode run "$SYNC" integrations
	[ "$status" -eq 0 ]
	[[ "$output" =~ repomix[[:space:]]+–[[:space:]]+–[[:space:]]+– ]]
}
