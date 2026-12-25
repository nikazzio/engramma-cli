#!/usr/bin/env bats
# One sync: the shared settings and the workspaces follow the same steps.

load helpers

setup() {
	setup_sandbox
	export TEST_ROOT SHARED="$ENGRAMMA_DIR/shared"
	mkdir -p "$SHARED/claude" "$ENGRAMMA_DIR/skills/review" "$HOME/.claude"
	echo "Shared rules" >"$SHARED/claude/CLAUDE.md"
	echo '{"theme": "dark"}' >"$SHARED/claude/settings.json"
	echo "Review skill" >"$ENGRAMMA_DIR/skills/review/SKILL.md"
	# shellcheck disable=SC2016 # links.txt expands it
	printf '%s\n' 'claude/CLAUDE.md ${CLAUDE_HOME}/CLAUDE.md' 'claude/settings.json ${CLAUDE_HOME}/settings.json merge' >"$SHARED/links.txt"
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	mkdir -p "$WORKSPACE"
}

teardown() {
	teardown_sandbox
}

sent() {
	git -C "$TEST_ROOT/archive.git" show "HEAD:$1"
}

publish() {
	rm -rf "$TEST_ROOT/publisher"
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/publisher"
	(cd "$TEST_ROOT/publisher" && eval "$1" && git add -A && git commit -qm "From another computer" && git push -q)
}

json() {
	"$PYTHON" -c "import json,sys; d=json.load(sys.stdin); print($1)"
}

@test "sync without a name applies, saves and sends the shared settings and the workspaces" {
	run "$SYNC" sync
	[ "$status" -eq 1 ]
	[[ "$output" == *"Apply the shared settings to this computer"*"CLAUDE.md"*"demo/alpha · Clone"* ]]
	[ ! -e "$HOME/.claude/CLAUDE.md" ]
	[ ! -e "$WORKSPACE/alpha" ]

	echo "New shared rule" >>"$SHARED/claude/CLAUDE.md"
	echo "New note" >>"$NOTES/docs/guide.md"
	run_in_terminal 120 'y\n' 'timeout 30 "$SYNC" sync'
	[ "$status" -eq 0 ]
	[ "$(grep -o 'y/N' <<<"$output" | wc -l)" -eq 1 ]
	[[ "$output" == *"Apply sync to everything on this computer?"* ]]
	[ -L "$HOME/.claude/CLAUDE.md" ]
	[ -d "$WORKSPACE/alpha/.git" ]
	sent shared/claude/CLAUDE.md | grep -q "New shared rule"
	sent workspaces/demo/docs/guide.md | grep -q "New note"
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]

	run "$SYNC" check --local
	[ "$status" -eq 0 ]
}

@test "sync shared saves and sends the shared settings alone" {
	echo "New shared rule" >>"$SHARED/claude/CLAUDE.md"
	echo tool >"$ENGRAMMA_DIR/skills-ignore.txt"
	echo "New note" >>"$NOTES/docs/guide.md"
	run "$SYNC" sync shared --yes
	[ "$status" -eq 0 ]
	[ -L "$HOME/.claude/CLAUDE.md" ]
	[ ! -e "$WORKSPACE/alpha" ]
	sent shared/claude/CLAUDE.md | grep -q "New shared rule"
	[ "$(sent skills-ignore.txt)" = tool ]
	[ "$(git -C "$ENGRAMMA_DIR" status --porcelain)" = " M workspaces/demo/docs/guide.md" ]
}

@test "sync of a workspace leaves the shared settings alone" {
	echo "New shared rule" >>"$SHARED/claude/CLAUDE.md"
	run "$SYNC" sync demo --yes
	[ "$status" -eq 0 ]
	[ ! -e "$HOME/.claude/CLAUDE.md" ]
	[ "$(git -C "$ENGRAMMA_DIR" status --porcelain)" = " M shared/claude/CLAUDE.md" ]
}

@test "a setting changed on this computer reaches the archive in the same sync" {
	"$SYNC" sync --yes >/dev/null
	echo '{"theme": "light"}' >"$HOME/.claude/settings.json"
	run "$SYNC" sync --dry-run
	[[ "$output" == *"settings changed on this computer"* ]]
	run "$SYNC" sync --yes
	[ "$status" -eq 0 ]
	sent shared/claude/settings.json | grep -q light
}

@test "a credential in the settings of this computer is named in the plan and never sent" {
	"$SYNC" sync --yes >/dev/null
	local token="ghp_$(printf 'a1B2%.0s' {1..9})"
	echo "{\"theme\": \"dark\", \"env\": {\"GITHUB_TOKEN\": \"$token\"}}" >"$HOME/.claude/settings.json"
	run "$SYNC" sync --dry-run
	[[ "$output" == *"env"*"to adopt"* && "$output" != *"$token"* ]]
	run "$SYNC" sync --yes
	[ "$status" -eq 1 ]
	run git -C "$TEST_ROOT/archive.git" log --all -p
	[[ "$output" != *"$token"* ]]
}

@test "a shared change that arrives with the archive needs a new approval" {
	"$SYNC" sync --yes >/dev/null
	publish 'echo "echo extra" >shared/extra.sh; echo "extra.sh \${HOME}/extra.sh" >>shared/links.txt'
	run_in_terminal 120 'y\nn\n' 'timeout 30 "$SYNC" sync'
	[[ "$output" == *"[y/N]"*"The archive changed after the plan"*"extra.sh"*"[y/N]"*"Nothing changed"* ]]
	[ ! -e "$HOME/extra.sh" ]
	run "$SYNC" sync --yes
	[ -L "$HOME/extra.sh" ]
}

@test "the JSON of a sync describes the shared settings" {
	run bash -c '"$SYNC" sync --json 2>/dev/null'
	[ "$status" -eq 1 ]
	[ "$(json 'd["format"], d["applied"], [w["name"] for w in d["workspaces"]], any("CLAUDE.md" in r["message"] for r in d["shared"])' <<<"$output")" = "engramma.sync-preview False ['demo'] True" ]
	run bash -c '"$SYNC" sync shared --yes --json 2>/dev/null'
	[ "$status" -eq 0 ]
	[ "$(json 'd["format"], d["ok"], d["workspaces"], any(r["status"] == "done" for r in d["shared"])' <<<"$output")" = "engramma.sync True [] True" ]
}

@test "a plan of the shared settings can stay local and open in a terminal" {
	run "$SYNC" sync shared --dry-run --local
	[ "$status" -eq 0 ]
	[[ "$output" == *"not contacted"*"Apply the shared settings"* ]]
	run_in_terminal 110 '\033' 'timeout 10 "$SYNC" sync shared --dry-run --browse'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Shared settings"* ]]
}

@test "the app syncs everything with the same result as the command" {
	cp -a "$ENGRAMMA_DIR" "$TEST_ROOT/start"
	echo "New shared rule" >>"$SHARED/claude/CLAUDE.md"
	run_in_terminal 130 '\033[Bs\033[C\n\033[D\033\033' 'stty rows 34; timeout 25 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Everything on this computer"*"Apply the shared settings"*"Apply sync to everything on this computer"*"Sync results"* ]]
	[ -L "$HOME/.claude/CLAUDE.md" ]
	[ -d "$WORKSPACE/alpha/.git" ]
	sent shared/claude/CLAUDE.md | grep -q "New shared rule"
	run "$SYNC" sync --yes --json
	[ "$(json '[r for r in d["shared"] if r["status"] == "done"], d["changes"]' <<<"$output")" = "[] []" ]
}

@test "a computer follows an archive whose shared folder was renamed" {
	"$SYNC" sync --yes >/dev/null
	echo '{"theme": "dark", "local": true}' >"$HOME/.claude/settings.json"
	# The computer as an earlier release left it: links into global/.
	git -C "$ENGRAMMA_DIR" mv shared global
	git -C "$ENGRAMMA_DIR" commit -qm "Earlier layout"
	git -C "$ENGRAMMA_DIR" push -q
	ln -sfn "$ENGRAMMA_DIR/global/claude/CLAUDE.md" "$HOME/.claude/CLAUDE.md"
	publish 'git mv global shared'

	run "$SYNC" sync --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"eng receive"* ]]
	"$SYNC" receive
	run "$SYNC" sync --yes
	[ "$status" -eq 0 ]
	[ "$(readlink "$HOME/.claude/CLAUDE.md")" = "$SHARED/claude/CLAUDE.md" ]
	[ -L "$HOME/.claude/skills/review" ]
	grep -q '"local": true' "$HOME/.claude/settings.json"
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
	run "$SYNC" check --local
	[ "$status" -eq 0 ]
}

# Findings of a check with their solution, one per line.
findings() {
	bash -c '"$SYNC" check "$@" --local --json 2>/dev/null' _ "$@" |
		"$PYTHON" -c 'import json,sys; [print(r["solved_by"], "|", r["suggestion"], "|", r["message"]) for r in json.load(sys.stdin)["results"] if r["status"] in ("problem", "planned")]'
}

@test "everything that check gives to sync is solved by the sync it names" {
	"$SYNC" sync --yes >/dev/null
	local broken
	broken() {
		rm "$HOME/.claude/CLAUDE.md" "$HOME/.claude/skills/review" "$HOME/.local/bin/eng" "$WORKSPACE/docs" "$WORKSPACE/alpha/CLAUDE.local.md"
		echo '{"theme": "light"}' >"$HOME/.claude/settings.json"
		"$SYNC" config set session_start check >/dev/null
		echo '{"theme": "light"}' >"$HOME/.claude/settings.json"
	}
	broken
	run findings
	[ "$(grep -c '^sync |' <<<"$output")" -ge 6 ]
	[[ "$output" == *"eng sync shared"* && "$output" == *"eng sync demo"* && "$output" != *"eng setup"* ]]

	# The complete sync solves all of them.
	run "$SYNC" sync --yes
	[ "$status" -eq 0 ]
	[ -z "$(findings)" ]

	# Each part solves its own.
	"$SYNC" config set session_start off >/dev/null
	broken
	"$SYNC" sync shared --yes >/dev/null
	run findings
	[[ "$output" == *"eng sync demo"* && "$output" != *"eng sync shared"* ]]
	"$SYNC" sync demo --yes >/dev/null
	[ -z "$(findings)" ]
}
