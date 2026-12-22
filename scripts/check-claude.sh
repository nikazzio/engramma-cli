#!/usr/bin/env bash
# Probe Claude Code startup with fixtures only. No account or model is required.
set -euo pipefail

claude="$(command -v claude)"
root="$(mktemp -d)"
trap 'rm -rf -- "$root"' EXIT
cd "$root"
isolated=(
	env -i "PATH=$PATH" "HOME=$root/home" "CLAUDE_CONFIG_DIR=$root/home/.claude"
	"XDG_DATA_HOME=$root/data" "XDG_STATE_HOME=$root/state"
	"XDG_CONFIG_HOME=$root/config" "XDG_CACHE_HOME=$root/cache"
	ANTHROPIC_API_KEY=fixture ANTHROPIC_BASE_URL=http://127.0.0.1:1
	CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 CLAUDE_CODE_MAX_RETRIES=0
)
mkdir -p home/.claude sample repo/.agents/skills repo/.claude/skills
"${isolated[@]}" git init -qb main repo
"${isolated[@]}" git -C repo -c user.name=Test -c user.email=test@example.com commit -qm "test: sample" --allow-empty
"${isolated[@]}" git -C repo worktree add -q -b second ../second
printf '%s\n' --- 'description: Sample skill' --- sample >sample/SKILL.md
ln -s "$root/sample" repo/.agents/skills/sample
"${isolated[@]}" "$claude" --version

probe() (
	cd "$root/$1"
	# Stop at the deliberately unavailable loopback API after startup.
	"${isolated[@]}" timeout 15 "$claude" -p sample --debug-file "$root/$2.log" >"$root/$2.out" 2>&1 || :
	grep -q "project: $3," "$root/$2.log"
)
probe second shared 0
memory="$root/home/.claude/projects/$(printf '%s' "$root/repo" | sed 's/[^a-zA-Z0-9]/-/g')/memory"
test -d "$memory"
probe repo shared_only 0
ln -s "$root/sample" repo/.claude/skills/sample
probe repo native 1
probe second worktree 1
test "$(find home/.claude/projects -type d -name memory | wc -l)" -eq 1
printf '{"autoMemoryDirectory":"%s/custom"}\n' "$root" >home/.claude/settings.json
probe repo override 1
test -d "$root/custom"
echo "Verified repository skill discovery, shared worktree memory and custom memory location."
