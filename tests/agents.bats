#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	SHARED="$ENGRAMMA_DIR/shared"
	mkdir -p "$SHARED/claude" "$ENGRAMMA_DIR/skills/demo-workflow" "$HOME/.local/bin"
	printf '# Test rules\n' >"$SHARED/claude/CLAUDE.md"
	printf '{}\n' >"$SHARED/claude/settings.json"
	archive_links 'claude/CLAUDE.md ${CLAUDE_HOME}/CLAUDE.md' 'claude/settings.json ${CLAUDE_HOME}/settings.json merge'
	printf '# Fake skill\n' >"$ENGRAMMA_DIR/skills/demo-workflow/SKILL.md"
	printf '# Workspace rules\n' >"$NOTES/AGENTS.md"
	archive_table requires 'claude = ""'
	printf '#!/bin/sh\nexit 0\n' >"$HOME/.local/bin/claude"
	cp "$HOME/.local/bin/claude" "$HOME/.local/bin/copilot"
	cp "$HOME/.local/bin/claude" "$HOME/.local/bin/codex"
	chmod +x "$HOME/.local/bin/"{claude,codex,copilot}
}

teardown() {
	teardown_sandbox
}

@test "an existing archive retains its Claude configuration and automatic memory" {
	"$SYNC" setup --yes >/dev/null
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ -L "$ENGRAMMA_CLAUDE_HOME/CLAUDE.md" ]
	[ -L "$(memory_dir_for "$WORKSPACE/alpha")" ]
	[ ! -e "$COPILOT_HOME" ]
}

@test "new archives start with no selected agents or memory import" {
	run "$SYNC" init "$HOME/new-archive"
	[ "$status" -eq 0 ]
	run "$SYNC" agents
	[ "$status" -eq 0 ]
	[[ "$output" == *"claude   disabled"* && "$output" == *"sync disabled"* ]]
	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[ ! -e "$ENGRAMMA_CLAUDE_HOME" ]
}

@test "selection validates the complete list and previews without saving or linking" {
	run "$SYNC" setup --yes --agents copilot,copilot
	[ "$status" -eq 2 ]
	run "$SYNC" setup --yes --agents copilot --claude-memory on
	[ "$status" -eq 2 ]
	run "$SYNC" setup --agents copilot --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"would save the selection"* && "$output" == *"Copilot personal instructions"* ]]
	[ ! -e "$COPILOT_HOME" ]
	[ ! -e "$XDG_CONFIG_HOME/engramma/agent-profiles" ]
}

@test "Copilot alone receives its rules, skills and private project context" {
	run "$SYNC" setup --yes --agents copilot
	[ "$status" -eq 0 ]
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	run "$SYNC" agents
	[[ "$output" == *"claude   disabled"* && "$output" == *"copilot  active"* ]]
	grep -q 'Test rules' "$COPILOT_HOME/copilot-instructions.md"
	[ -L "$COPILOT_HOME/skills/demo-workflow" ]
	[ ! -e "$ENGRAMMA_CLAUDE_HOME" ]
	[ ! -e "$CODEX_HOME" ]
	[ ! -e "$WORKSPACE/.claude" ]
	[ ! -e "$WORKSPACE/alpha/CLAUDE.local.md" ]
	cmp "$NOTES/AGENTS.md" "$WORKSPACE/alpha/.engramma-workspace.md"
	cmp "$NOTES/repo-notes/alpha.md" "$WORKSPACE/alpha/.engramma-notes.md"
	git -C "$WORKSPACE/alpha" check-ignore .engramma-workspace.md .engramma-notes.md
	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[ -z "$output" ]
}

@test "selection is independent for separate archives on the same computer" {
	"$SYNC" setup --yes --agents copilot
	local other="$TEST_ROOT/other"
	mkdir -p "$other/workspaces"
	git -C "$other" init -q
	printf 'format = 1\n[agents]\ndefault = []\n' >"$other/engramma.toml"
	run "$SYNC" --data-dir "$other" agents
	[ "$status" -eq 0 ]
	[[ "$output" == *"copilot  disabled"* ]]
	run "$SYNC" agents
	[[ "$output" == *"copilot  active"* ]]
}

@test "every active agent is told where the archive is and to search it first" {
	local rule="$ENGRAMMA_CLAUDE_HOME/rules/engramma.md" file
	mkdir -p "$CODEX_HOME"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$CODEX_HOME/config.toml"
	"$SYNC" setup --yes --agents claude,codex,copilot >/dev/null
	for file in "$rule" "$CODEX_HOME/AGENTS.md" "$COPILOT_HOME/copilot-instructions.md"; do
		grep -qF "${ENGRAMMA_DIR/#$HOME/\~}/workspaces/<name>/" "$file"
		grep -q 'search there first' "$file"
	done
	refute grep -rq 'search there first' "$ENGRAMMA_DIR/shared"
	run "$SYNC" check
	[[ "$output" != *"archive rule: out of date"* && "$output" != *"archive rule out of date"* ]]
	sed -i 's/search there first/changed/' "$rule"
	run "$SYNC" check
	[[ "$output" == *"Claude archive rule out of date"* ]]
	"$SYNC" sync shared --yes >/dev/null
	grep -q 'search there first' "$rule"
	echo '# Mine' >"$rule"
	run "$SYNC" sync shared --yes
	[[ "$output" == *"Claude archive rule"*"written by hand"* ]]
	[ "$(cat "$rule")" = '# Mine' ]
}

@test "a Claude directory linked to the archive does not receive the path of this computer" {
	mkdir -p "$SHARED/claude/rules" "$ENGRAMMA_CLAUDE_HOME"
	ln -s "$SHARED/claude/rules" "$ENGRAMMA_CLAUDE_HOME/rules"
	run "$SYNC" setup --yes --agents claude
	[[ "$output" == *"is linked to the archive"* ]]
	[ ! -e "$SHARED/claude/rules/engramma.md" ]
	rm -r "$ENGRAMMA_CLAUDE_HOME"
	mkdir "$ENGRAMMA_DIR/home"
	ln -s "$ENGRAMMA_DIR/home" "$ENGRAMMA_CLAUDE_HOME"
	run "$SYNC" setup --yes --agents claude
	[[ "$output" == *"is linked to the archive"* ]]
	[ ! -e "$ENGRAMMA_DIR/home/rules" ]
}

@test "Copilot and Codex can be selected without Claude and each sees the shared rules" {
	mkdir -p "$CODEX_HOME"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$CODEX_HOME/config.toml"
	run "$SYNC" setup --yes --agents codex,copilot
	[ "$status" -eq 0 ]
	grep -q 'Test rules' "$CODEX_HOME/AGENTS.md"
	grep -q 'Test rules' "$COPILOT_HOME/copilot-instructions.md"
	[ ! -e "$ENGRAMMA_CLAUDE_HOME" ]
}

@test "without Claude a team AGENTS.md gets no CLAUDE.local.md and no precedence warning" {
	mkdir -p "$CODEX_HOME"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$CODEX_HOME/config.toml"
	"$SYNC" setup --yes --agents codex,copilot >/dev/null
	"$SYNC" sync --yes demo >/dev/null
	echo "team rules" >"$WORKSPACE/alpha/AGENTS.md"
	git -C "$WORKSPACE/alpha" add AGENTS.md
	git -C "$WORKSPACE/alpha" commit --quiet -m "team rules"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ ! -e "$WORKSPACE/alpha/CLAUDE.local.md" ]
	[ -f "$WORKSPACE/alpha/.engramma-notes.md" ]
	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	[[ "$output" != *"coexist"* ]]
}

@test "Copilot personal instructions and team-owned context are preserved" {
	mkdir -p "$COPILOT_HOME"
	printf '# Hand-written instructions\n' >"$COPILOT_HOME/copilot-instructions.md"
	run "$SYNC" setup --yes --agents copilot
	[ "$status" -eq 1 ]
	[[ "$output" == *"written by hand"* ]]
	grep -qx '# Hand-written instructions' "$COPILOT_HOME/copilot-instructions.md"
	local seed="$TEST_ROOT/seeds/alpha"
	git -C "$seed" switch -q develop
	printf '# Team rules\n' >"$seed/.engramma-workspace.md"
	git -C "$seed" add .engramma-workspace.md
	git -C "$seed" commit -qm 'Team rule'
	git -C "$seed" push -q "$(remote_path alpha)" develop
	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"leaving the team's file untouched"* ]]
	grep -qx '# Team rules' "$WORKSPACE/alpha/.engramma-workspace.md"
	refute grep -qF '/.engramma-workspace.md' "$WORKSPACE/alpha/.git/info/exclude"
}

@test "turning Claude memory off freezes linked copies in both active and old paths" {
	"$SYNC" setup --yes >/dev/null
	"$SYNC" sync --yes demo >/dev/null
	local memory old="$ENGRAMMA_CLAUDE_HOME/projects/old-project/memory"
	memory="$(memory_dir_for "$WORKSPACE/alpha")"
	mkdir -p "${old%/*}"
	ln -s "$NOTES/memory/alpha" "$old"
	run "$SYNC" setup --yes --claude-memory off
	[ "$status" -eq 0 ]
	[ ! -L "$memory" ]
	[ ! -L "$old" ]
	cmp "$memory/MEMORY.md" "$NOTES/memory/alpha/MEMORY.md"
	cmp "$old/MEMORY.md" "$NOTES/memory/alpha/MEMORY.md"
	[ -L "$ENGRAMMA_CLAUDE_HOME/CLAUDE.md" ]
	printf 'new local memory\n' >>"$memory/MEMORY.md"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	refute grep -q 'new local memory' "$NOTES/memory/alpha/MEMORY.md"
}

@test "an existing failure during detach leaves memory enabled and untouched" {
	"$SYNC" sync --yes demo >/dev/null
	local memory
	memory="$(memory_dir_for "$WORKSPACE/alpha")"
	printf '#!/bin/sh\nexit 1\n' >"$HOME/.local/bin/cp"
	chmod +x "$HOME/.local/bin/cp"
	run "$SYNC" setup --yes --claude-memory off
	[ "$status" -eq 1 ]
	[ -L "$memory" ]
	run "$SYNC" agents
	[[ "$output" == *"Claude memory: synced"* ]]
}

@test "when memory is off save and sync commit project notes without pending memory files" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add -A
	git -C "$ENGRAMMA_DIR" commit -qm 'Test archive'
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin main
	"$SYNC" setup --yes --agents copilot >/dev/null
	printf 'memory to keep local\n' >>"$NOTES/memory/alpha/MEMORY.md"
	printf 'synced note\n' >>"$NOTES/repo-notes/alpha.md"
	run "$SYNC" save demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"Claude memory excluded from the save of demo"* ]]
	[[ "$(git -C "$TEST_ROOT/archive.git" show main:workspaces/demo/memory/alpha/MEMORY.md)" != *"memory to keep local"* ]]
	printf 'second note\n' >>"$NOTES/repo-notes/alpha.md"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"Claude memory excluded from the save of demo"* ]]
	[[ "$(git -C "$TEST_ROOT/archive.git" show main:workspaces/demo/repo-notes/alpha.md)" == *"second note"* ]]
	[[ "$(git -C "$TEST_ROOT/archive.git" show main:workspaces/demo/memory/alpha/MEMORY.md)" != *"memory to keep local"* ]]
	grep -q 'memory to keep local' "$NOTES/memory/alpha/MEMORY.md"
}

@test "detaching all preserves Copilot skills and context as local copies" {
	"$SYNC" setup --yes --agents copilot
	"$SYNC" sync --yes demo
	run "$SYNC" detach --yes all
	[ "$status" -eq 0 ]
	[ ! -L "$COPILOT_HOME/skills/demo-workflow" ]
	[ -f "$COPILOT_HOME/skills/demo-workflow/SKILL.md" ]
	[ ! -L "$WORKSPACE/alpha/.engramma-workspace.md" ]
	[ -f "$WORKSPACE/alpha/.engramma-notes.md" ]
}

@test "switching to Claude freezes Copilot context but keeps the workspace rules connected" {
	"$SYNC" setup --yes --agents copilot
	"$SYNC" sync --yes demo
	run "$SYNC" setup --yes --agents claude --claude-memory off
	[ "$status" -eq 0 ]
	[ ! -L "$COPILOT_HOME/skills/demo-workflow" ]
	[ -f "$COPILOT_HOME/skills/demo-workflow/SKILL.md" ]
	[ -L "$WORKSPACE/AGENTS.md" ]
	[ ! -L "$WORKSPACE/alpha/.engramma-workspace.md" ]
	[ ! -L "$WORKSPACE/alpha/.engramma-notes.md" ]
	cmp "$NOTES/AGENTS.md" "$WORKSPACE/alpha/.engramma-workspace.md"
}

@test "default_agents replaces the agents of the archive defaults until this computer chooses" {
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	archive_table agents 'default = ["claude", "codex"]' 'claude_memory = false'
	echo 'default_agents = "copilot"' >"$XDG_CONFIG_HOME/engramma/config.toml"
	run "$SYNC" agents
	[ "$status" -eq 0 ]
	[[ "$output" == *"copilot  active"* && "$output" == *"claude   disabled"* ]]

	echo 'default_agents = "claude"' >"$XDG_CONFIG_HOME/engramma/config.toml"
	run "$SYNC" agents
	[[ "$output" == *"claude   active"* && "$output" == *"sync disabled"* ]]

	"$SYNC" setup --yes --agents codex >/dev/null
	run "$SYNC" agents
	[[ "$output" == *"codex    active"* && "$output" == *"claude   disabled"* ]]
}

@test "repository skill links follow Claude selection without removing shared skills" {
	mkdir -p "$NOTES/skills/alpha/layout"
	echo layout >"$NOTES/skills/alpha/layout/SKILL.md"
	"$SYNC" setup --yes --agents copilot >/dev/null
	"$SYNC" sync --yes demo >/dev/null
	local repo="$WORKSPACE/alpha"
	[ -L "$repo/.agents/skills/layout" ]
	[ ! -e "$repo/.claude/skills/layout" ]
	"$SYNC" setup --yes --agents claude,copilot >/dev/null
	"$SYNC" sync --yes demo >/dev/null
	[ -L "$repo/.claude/skills/layout" ]
	"$SYNC" setup --yes --agents copilot >/dev/null
	[ ! -L "$repo/.claude/skills/layout" ]
	[ "$(cat "$repo/.claude/skills/layout/SKILL.md")" = layout ]
	[ -L "$repo/.agents/skills/layout" ]
	"$SYNC" setup --yes --agents claude,copilot >/dev/null
	"$SYNC" sync --yes demo >/dev/null
	[ "$(readlink "$repo/.claude/skills/layout")" = "$NOTES/skills/alpha/layout" ]
}

@test "repository skill edits survive re-enabling Claude and stay out of worktree copies" {
	local skill="$NOTES/skills/alpha/layout" repo="$WORKSPACE/alpha"
	mkdir -p "$skill"
	echo original >"$skill/SKILL.md"
	"$SYNC" setup --yes --agents claude,copilot >/dev/null
	"$SYNC" sync --yes demo >/dev/null
	"$SYNC" setup --yes --agents copilot >/dev/null
	echo edited >"$repo/.claude/skills/layout/SKILL.md"
	"$SYNC" setup --yes --agents claude,copilot >/dev/null
	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[ ! -L "$repo/.claude/skills/layout" ]
	[ "$(cat "$repo/.claude/skills/layout/SKILL.md")" = edited ]
	[ "$(cat "$skill/SKILL.md")" = original ]
	run grep -Fx .claude/skills/layout "$repo/.worktreeinclude"
	[ "$status" -eq 1 ]
	grep -Fxq .agents/skills/layout "$repo/.worktreeinclude"
}
