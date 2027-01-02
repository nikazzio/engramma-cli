#!/usr/bin/env bats
# One sync: the shared files and the workspaces follow the same steps.

load helpers

setup() {
	setup_sandbox
	export TEST_ROOT SHARED="$ENGRAMMA_DIR/shared"
	mkdir -p "$SHARED/claude" "$ENGRAMMA_DIR/skills/review" "$HOME/.claude"
	echo "Shared rules" >"$SHARED/claude/CLAUDE.md"
	echo '{"theme": "dark"}' >"$SHARED/claude/settings.json"
	echo "Review skill" >"$ENGRAMMA_DIR/skills/review/SKILL.md"
	# shellcheck disable=SC2016 # engramma.toml expands it
	archive_links 'claude/CLAUDE.md ${CLAUDE_HOME}/CLAUDE.md' 'claude/settings.json ${CLAUDE_HOME}/settings.json merge'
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

@test "sync without a name applies, saves and sends the shared files and the workspaces" {
	run "$SYNC" sync
	[ "$status" -eq 1 ]
	[[ "$output" == *"Apply the shared files to this computer"*"CLAUDE.md"*"demo/alpha · Clone"* ]]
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

@test "sync shared saves and sends the shared files alone" {
	echo "New shared rule" >>"$SHARED/claude/CLAUDE.md"
	sed -i '1a ignored_skills = ["tool"]' "$ENGRAMMA_DIR/engramma.toml"
	echo "New note" >>"$NOTES/docs/guide.md"
	run "$SYNC" sync shared --yes
	[ "$status" -eq 0 ]
	[ -L "$HOME/.claude/CLAUDE.md" ]
	[ ! -e "$WORKSPACE/alpha" ]
	sent shared/claude/CLAUDE.md | grep -q "New shared rule"
	sent engramma.toml | grep -qx 'ignored_skills = \["tool"\]'
	[ "$(git -C "$ENGRAMMA_DIR" status --porcelain)" = " M workspaces/demo/docs/guide.md" ]
}

@test "sync of a workspace leaves the shared files alone" {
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
	publish 'echo "echo extra" >shared/extra.sh; printf "[[links]]\nfile = \"extra.sh\"\nto = \"\${HOME}/extra.sh\"\n" >>engramma.toml'
	run_in_terminal 120 'y\nn\n' 'timeout 30 "$SYNC" sync'
	[[ "$output" == *"[y/N]"*"The archive changed after the plan"*"extra.sh"*"[y/N]"*"Nothing changed"* ]]
	[ ! -e "$HOME/extra.sh" ]
	run "$SYNC" sync --yes
	[ -L "$HOME/extra.sh" ]
}

@test "the JSON of a sync describes the shared files" {
	run bash -c '"$SYNC" sync --json 2>/dev/null'
	[ "$status" -eq 1 ]
	[ "$(json 'd["format"], d["applied"], [w["name"] for w in d["workspaces"]], any("CLAUDE.md" in r["message"] for r in d["shared"])' <<<"$output")" = "engramma.sync-preview False ['demo'] True" ]
	run bash -c '"$SYNC" sync shared --yes --json 2>/dev/null'
	[ "$status" -eq 0 ]
	[ "$(json 'd["format"], d["ok"], d["workspaces"], any(r["status"] == "done" for r in d["shared"])' <<<"$output")" = "engramma.sync True [] True" ]
}

@test "a plan of the shared files can stay local and open in a terminal" {
	run "$SYNC" sync shared --dry-run --local
	[ "$status" -eq 0 ]
	[[ "$output" == *"not contacted"*"Apply the shared files"* ]]
	run_in_terminal 110 '\033' 'timeout 10 "$SYNC" sync shared --dry-run --browse'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Shared files"* ]]
}

@test "the app syncs everything with the same result as the command" {
	cp -a "$ENGRAMMA_DIR" "$TEST_ROOT/start"
	echo "New shared rule" >>"$SHARED/claude/CLAUDE.md"
	run_in_terminal 130 '\033[D\033[B\033[Bs\033[C\n\033[D\033\033' 'stty rows 34; timeout 25 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"All workspaces + shared"*"Apply the shared files"*"Apply sync to everything on this computer"*"Sync results"* ]]
	[ -L "$HOME/.claude/CLAUDE.md" ]
	[ -d "$WORKSPACE/alpha/.git" ]
	sent shared/claude/CLAUDE.md | grep -q "New shared rule"
	run "$SYNC" sync --yes --json
	[ "$(json '[r for r in d["shared"] if r["status"] == "done"], d["changes"]' <<<"$output")" = "[] []" ]
}

@test "a computer follows an archive converted by another one" {
	"$SYNC" sync --yes >/dev/null
	echo '{"theme": "dark", "local": true}' >"$HOME/.claude/settings.json"
	# The computer as an earlier release left it: links into global/.
	git -C "$ENGRAMMA_DIR" mv shared global
	mv "$ENGRAMMA_DIR/engramma.toml" "$TEST_ROOT/"
	git -C "$ENGRAMMA_DIR" commit -qam "Earlier format"
	git -C "$ENGRAMMA_DIR" push -q
	ln -sfn "$ENGRAMMA_DIR/global/claude/CLAUDE.md" "$HOME/.claude/CLAUDE.md"
	publish 'git mv global shared; cp "$TEST_ROOT/engramma.toml" .'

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
		"$PYTHON" -c 'import json,sys; print("read"); [print(r["solved_by"], "|", r["suggestion"], "|", r["message"]) for r in json.load(sys.stdin)["results"] if r["status"] in ("problem", "planned")]'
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
	[ "$(findings)" = read ]

	# Each part solves its own.
	"$SYNC" config set session_start off >/dev/null
	broken
	"$SYNC" sync shared --yes >/dev/null
	run findings
	[[ "$output" == *"eng sync demo"* && "$output" != *"eng sync shared"* ]]
	"$SYNC" sync demo --yes >/dev/null
	[ "$(findings)" = read ]
}

@test "an empty shared folder does not stop a sync" {
	rm -r "$ENGRAMMA_DIR/skills"
	git -C "$ENGRAMMA_DIR" commit -qam "No skills"
	mkdir "$ENGRAMMA_DIR/skills"
	echo "New shared rule" >>"$SHARED/claude/CLAUDE.md"
	run "$SYNC" sync --yes
	[ "$status" -eq 0 ]
	sent shared/claude/CLAUDE.md | grep -q "New shared rule"
}

@test "shared files changed while the question is open need a new approval" {
	export SHARED
	run env -u CI -u NO_COLOR TERM=xterm-256color SHELL=/bin/bash bash -c '
		{ for ((i = 0; i < 100; i++)); do
			if grep -q "y/N" "$TEST_ROOT/frame" 2>/dev/null; then
				echo extra >"$SHARED/extra"
				printf "[[links]]\nfile = \"extra\"\nto = \"\${HOME}/extra\"\n" >>"$ENGRAMMA_DIR/engramma.toml"
				break
			fi
			sleep 0.1
		done; printf "y\n"; sleep 4; printf "n\n"; } | timeout 30 script -qefc "\"$SYNC\" sync shared" "$TEST_ROOT/frame"'
	[[ "$output" == *"[y/N]"*"The archive changed after the plan"*"extra"*"[y/N]"*"Nothing changed"* ]]
	[ ! -e "$HOME/extra" ]
}

@test "a refused shared setting does not hold the notes of a workspace" {
	"$SYNC" sync --yes >/dev/null
	echo "{\"theme\": \"dark\", \"token\": \"ghp_$(printf 'a1B2%.0s' {1..9})\"}" >"$HOME/.claude/settings.json"
	echo "New note" >>"$NOTES/docs/guide.md"
	run "$SYNC" sync --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"Cannot commit shared files"* ]]
	sent workspaces/demo/docs/guide.md | grep -q "New note"
}

@test "a converted archive keeps what happened to its links before" {
	mkdir -p "$SHARED/mise"
	echo '[tools]' >"$SHARED/mise/config.toml"
	echo 'echo old' >"$SHARED/old.sh"
	# shellcheck disable=SC2016 # engramma.toml expands it
	add_link 'mise/config.toml' '${XDG_CONFIG_HOME}/mise/config.toml'
	add_link 'old.sh' '${HOME}/old.sh'
	"$SYNC" sync --yes >/dev/null
	# An earlier format kept the links in a list and the files in global.
	git -C "$ENGRAMMA_DIR" mv shared global
	mv "$ENGRAMMA_DIR/engramma.toml" "$TEST_ROOT/"
	# shellcheck disable=SC2016 # the archive has the placeholders
	printf '%s\n' 'claude/CLAUDE.md ${CLAUDE_HOME}/CLAUDE.md' 'mise/config.toml ${XDG_CONFIG_HOME}/mise/config.toml' 'old.sh ${HOME}/old.sh' >"$ENGRAMMA_DIR/global/links.txt"
	git -C "$ENGRAMMA_DIR" add -A
	git -C "$ENGRAMMA_DIR" commit -qm "Earlier format"
	# Without the history of engramma.toml only the former list knows the links.
	git -C "$ENGRAMMA_DIR" reset -q --soft "$(git -C "$ENGRAMMA_DIR" commit-tree -m "Earlier format" 'HEAD^{tree}')"
	git -C "$ENGRAMMA_DIR" push -qf
	ln -sfn "$ENGRAMMA_DIR/global/mise/config.toml" "$XDG_CONFIG_HOME/mise/config.toml"
	ln -sfn "$ENGRAMMA_DIR/global/old.sh" "$HOME/old.sh"
	ln -sfn "$ENGRAMMA_DIR/global/claude/CLAUDE.md" "$HOME/.claude/CLAUDE.md"
	# Another computer converts the archive, moves one link and removes one file.
	publish 'git rm -q global/old.sh global/links.txt; git mv global shared; sed "s#}/mise/config.toml#}/mise/conf.d/engramma.toml#; /^file = \"old.sh\"/,\$d" "$TEST_ROOT/engramma.toml" | sed "\$d" >engramma.toml; git add engramma.toml'

	run "$SYNC" sync --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"must be converted"*"eng receive"* ]]
	"$SYNC" receive
	run "$SYNC" sync --yes
	[ "$status" -eq 0 ]
	[ "$(readlink "$XDG_CONFIG_HOME/mise/conf.d/engramma.toml")" = "$SHARED/mise/config.toml" ]
	[ ! -L "$XDG_CONFIG_HOME/mise/config.toml" ]
	[ ! -L "$HOME/old.sh" ]
	[ "$(cat "$HOME/old.sh")" = "echo old" ]
	[ "$(findings)" = read ]
}

@test "setup refuses to clone an archive in an earlier format and says when settings wait to be sent" {
	git -C "$ENGRAMMA_DIR" rm -q --cached engramma.toml
	git -C "$ENGRAMMA_DIR" commit -qm "Earlier format"
	git -C "$ENGRAMMA_DIR" push -q
	run env -u ENGRAMMA_DIR "$SYNC" setup --yes "file://$TEST_ROOT/archive.git" "$HOME/clone"
	[ "$status" -eq 1 ]
	[[ "$output" == *"Convert it on the computer that uses it"* ]]
	[ ! -e "$HOME/clone" ]

	git -C "$ENGRAMMA_DIR" add engramma.toml
	git -C "$ENGRAMMA_DIR" commit -qm "Current format"
	"$SYNC" setup --yes >/dev/null
	echo '{"theme": "light"}' >"$HOME/.claude/settings.json"
	run "$SYNC" setup --yes
	[[ "$output" == *"added to the archive, not sent yet"*"eng sync shared"* ]]
}

@test "check and sync name the same archive work for every part" {
	"$SYNC" sync --yes >/dev/null
	echo "New note" >>"$NOTES/docs/guide.md"
	echo "New shared rule" >>"$SHARED/claude/CLAUDE.md"
	mkdir -p "$ENGRAMMA_DIR/workspaces/away"
	echo "# Away" >"$ENGRAMMA_DIR/workspaces/away/workspace.toml"

	run findings
	[[ "$output" == *"sync | eng sync demo | demo: 1 file to save and send"* ]]
	[[ "$output" == *"sync | eng sync shared | shared: 1 file to save and send"* ]]
	run findings demo
	[[ "$output" == *"demo: 1 file"* && "$output" != *"shared: 1 file"* ]]
	run findings shared
	[[ "$output" == *"shared: 1 file"* && "$output" != *"demo: 1 file"* ]]
	run "$SYNC" check --local
	[[ "$output" == *"away: 1 file to save and send"*"eng save away"* ]]
	run "$SYNC" sync --dry-run
	[[ "$output" == *"Not on this computer, left out: away"* ]]

	"$SYNC" save demo --no-push >/dev/null
	for part in "" demo shared; do
		# shellcheck disable=SC2086 # the empty part covers everything
		run findings $part
		[[ "$output" == *"1 commit to send"* ]]
	done
	"$SYNC" sync demo --yes >/dev/null
	[ "$(findings demo)" = read ]
	"$SYNC" sync --yes >/dev/null
	[ "$(findings)" = read ]
}

@test "the plan names what arrives and warns when both sides changed a file" {
	"$SYNC" sync --yes >/dev/null
	publish 'echo "From there" | cat - shared/claude/CLAUDE.md >t; mv t shared/claude/CLAUDE.md; mkdir -p skills/new; echo new >skills/new/SKILL.md'
	run "$SYNC" sync --dry-run
	[[ "$output" == *"skills/new/SKILL.md"*"New shared files arrive with the archive"* && "$output" != *"Changed on both sides"* ]]

	printf '\n\n\n\nFrom here\n' >>"$SHARED/claude/CLAUDE.md"
	run "$SYNC" sync --dry-run
	[[ "$output" == *"Changed on both sides"*"shared/claude/CLAUDE.md"*"pull --rebase --autostash"*"Paused"* ]]
	run "$SYNC" sync --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"Both sides changed: nothing was sent"* ]]
	run "$SYNC" check
	[ "$status" -eq 1 ]
	local command
	command="$(grep -o 'git -C .* pull --rebase --autostash' <<<"$output" | head -1)"
	[ -n "$command" ]
	eval "$command"
	run "$SYNC" sync --yes
	[ "$status" -eq 0 ]
	[ "$(sent shared/claude/CLAUDE.md | grep -c 'From')" -eq 2 ]
}

@test "without a remote check and sync agree that all is in place" {
	git -C "$ENGRAMMA_DIR" remote remove origin
	echo "New note" >>"$NOTES/docs/guide.md"
	run "$SYNC" sync --yes
	[ "$status" -eq 0 ]
	[[ "$output" == *"No remote configured: the archive stays on this computer"* ]]
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
	run "$SYNC" check
	[ "$status" -eq 0 ]
}

@test "programs alone never look complete when the archive did not arrive" {
	"$SYNC" sync --yes >/dev/null
	publish 'echo more >>shared/claude/CLAUDE.md'
	run "$SYNC" check tools
	[[ "$output" == *"1 commit to receive"* ]]
	mv "$TEST_ROOT/archive.git" "$TEST_ROOT/away.git"
	run "$SYNC" sync tools --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"the archive was not received"* ]]
}

@test "a refused file is named in JSON without its value" {
	"$SYNC" sync --yes >/dev/null
	local token
	token="ghp_$(printf 'a1B2%.0s' {1..9})"
	echo "$token" >>"$NOTES/docs/guide.md"
	run bash -c '"$SYNC" sync demo --yes --json 2>/dev/null'
	[ "$status" -eq 1 ]
	[[ "$output" == *"Cannot commit workspace context"*"guide.md"* && "$output" != *"$token"* ]]
}

@test "the output of a hook of the archive stays out of JSON and logs" {
	"$SYNC" sync --yes >/dev/null
	echo "New note" >>"$NOTES/docs/guide.md"
	printf '#!/bin/sh\necho private-hook-text >&2\nexit 1\n' >"$ENGRAMMA_DIR/.git/hooks/pre-commit"
	chmod +x "$ENGRAMMA_DIR/.git/hooks/pre-commit"
	run bash -c '"$SYNC" sync demo --yes --json 2>/dev/null'
	[ "$status" -eq 1 ]
	[[ "$output" == *"Cannot commit workspace context"* && "$output" != *"private-hook-text"* ]]
	refute grep -rq private-hook-text "$XDG_STATE_HOME"
}

@test "a workspace folder with shell characters never enters a command" {
	mkdir "$ENGRAMMA_DIR/workspaces/x;touch pwned"
	echo note >"$ENGRAMMA_DIR/workspaces/x;touch pwned/README.md"
	run findings
	[[ "$output" == *"None | None | 1 file in a workspace with an invalid name"* ]]
	[[ "$output" != *"eng save x;"* && "$output" != *"eng sync x;"* ]]
}

@test "without an archive check sends nobody to sync" {
	run env -u ENGRAMMA_DIR "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"eng init"* && "$output" != *"eng sync"* ]]
}

@test "the app offers the sync of the checked part and it solves the finding" {
	"$SYNC" sync --yes >/dev/null
	echo "New note" >>"$NOTES/docs/guide.md"
	run_in_terminal 130 '\033[D\033[B/demo\tcs\033[C\n\033[D\033\033\033\033' 'stty rows 34; timeout 25 "$SYNC" --color never app'
	[[ "$output" == *"demo: 1 file to save and send"*"Sync previews the changes"*"[ Sync demo  s ]"*"Sync results"* ]]
	sent workspaces/demo/docs/guide.md | grep -q "New note"
}

@test "finished branches of every workspace are one question after the work is sent" {
	mkdir -p "$ENGRAMMA_DIR/workspaces/other"
	# The folder has the same name in both workspaces.
	printf '[repos]\nalpha = "%s"\n' "$(remote_path beta)" >"$ENGRAMMA_DIR/workspaces/other/workspace.toml"
	"$SYNC" sync demo other --yes >/dev/null
	local second="$HOME/workspace/other/alpha"
	git -C "$WORKSPACE/alpha" branch issue/one
	git -C "$second" branch issue/two
	echo "New note" >>"$NOTES/docs/guide.md"
	run_in_terminal 110 'y\n' 'timeout 12 "$SYNC" sync --yes --plain'
	[ "$status" -eq 0 ]
	[ "$(grep -c 'Delete these 2 branches?' <<<"$output")" -eq 1 ]
	[[ "$output" == *"commit pushed"*"FINISHED BRANCHES"*"demo/alpha"*"issue/one"*"other/alpha"*"issue/two"*"Delete these 2 branches?"* ]]
	refute git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/one
	refute git -C "$second" rev-parse --verify --quiet refs/heads/issue/two
}

@test "a sync with JSON never asks about the finished branches" {
	"$SYNC" sync demo --yes >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/one
	run_in_terminal 110 '' 'timeout 12 "$SYNC" sync demo --yes --json'
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 branch left"* && "$output" != *"FINISHED BRANCHES"* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/one
}

@test "Ctrl+C at the finished branches keeps them and the outcome of the sync" {
	"$SYNC" sync --yes >/dev/null
	"$SYNC" sync demo --yes >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/one
	printf '#!/bin/sh\nexit 1\n' >"$TEST_ROOT/archive.git/hooks/pre-receive"
	chmod +x "$TEST_ROOT/archive.git/hooks/pre-receive"
	export TEST_ROOT
	local answer
	for answer in '\003' 'c' ; do
		echo "Note $answer" >>"$NOTES/docs/guide.md"
		rm -f "$TEST_ROOT/frame"
		ANSWER="$answer" run env -u CI TERM=xterm-256color SHELL=/bin/bash bash -c '
			wait_for() { for ((i = 0; i < 150; i++)); do grep -q "$1" "$TEST_ROOT/frame" 2>/dev/null && return; sleep 0.1; done; }
			{
				wait_for "choose"; printf "$ANSWER"
				[ "$ANSWER" != c ] || { wait_for "1 selected"; printf "\003"; }
				sleep 1
			} | timeout 20 script -qefc "stty rows 34 cols 110; \"$SYNC\" sync demo --yes --plain" "$TEST_ROOT/frame"'
		[ "$status" -eq 1 ]
		[[ "$output" == *"FINISHED BRANCHES"*"problem to solve"* && "$output" != *"Sync interrupted"* ]]
		run "$SYNC" log --plain
		[[ "$output" == *"Archive push failed"* && "$output" != *nterrupted* ]]
		git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/one
	done
}

@test "a finished branch open in another worktree is not offered" {
	"$SYNC" sync demo --yes >/dev/null
	git -C "$WORKSPACE/alpha" worktree add -q -b issue/open "$TEST_ROOT/open" develop
	git -C "$WORKSPACE/alpha" branch issue/one
	run "$SYNC" sync demo --yes --prune --json
	[ "$status" -eq 0 ]
	[[ "$output" == *"demo: alpha: local branch issue/one deleted"* && "$output" != *"issue/open"* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/open
}

# The rows of the short summary, without colors, from the title to the first blank line.
glance() {
	"$PYTHON" - "$1" <<'PY'
import re, sys
text = re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]", "\n", open(sys.argv[1]).read())
words = r"(received?|apply|applied|cloned?|updated?|switch(?:ed)?|link(?:ed)?|saved?|sen[dt]|installe?d?|deleted|skip(?:ped)?|to fix|warnings|no change|not here|nothing)"
rows = []
for line in re.split(r"[\r\n]+", text):
    line = line.split("│")[-1]
    found = re.search(r"[^\w\s] " + words + r"  +(.*?)\s*$", line)
    if found:
        row = re.sub(r"\s+", " ", found[0]).strip()
        if row not in rows:
            rows.append(row)
print("\n".join(rows))
PY
}

@test "the short plan and the first item of the app have the same rows" {
	unset ENGRAMMA_VERBOSE
	mkdir -p "$ENGRAMMA_DIR/workspaces/away"
	echo '# Away' >"$ENGRAMMA_DIR/workspaces/away/workspace.toml"
	git -C "$ENGRAMMA_DIR" add -A && git -C "$ENGRAMMA_DIR" commit -qm away && git -C "$ENGRAMMA_DIR" push -q
	"$SYNC" sync demo --yes >/dev/null
	git -C "$WORKSPACE/alpha" switch -qc issue/done develop
	rm -rf "$WORKSPACE/beta"
	echo "New note" >>"$NOTES/docs/guide.md"
	run_in_terminal 140 'n\n' 'stty rows 40; timeout 12 "$SYNC" --color never sync'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync plan"*"clone"*"1 repo"*"demo/beta"*"switch"*"1 branch"*"demo/alpha to develop"*"save"*"1 file"*"demo 1"*"send"*"1 commit"*"not here"*"away"*"[y] yes · [n] no · [d] details"*"Nothing changed"* ]]
	[[ "$output" != *"3. Update code"* ]]
	printf '%s' "$output" >"$TEST_ROOT/shell"
	run_in_terminal 140 '\033[D\033[B\033[Bs\033[D\033[D\033\033' 'stty rows 40; timeout 12 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "${output##*Sync preview}" == *"Summary"*"1 commit"*"away"*"Shared file changes"* ]]
	printf '%s' "${output##*Sync preview}" >"$TEST_ROOT/app"
	glance "$TEST_ROOT/shell" >"$TEST_ROOT/shell.rows"
	glance "$TEST_ROOT/app" >"$TEST_ROOT/app.rows"
	[ -s "$TEST_ROOT/shell.rows" ]
	local row
	while IFS= read -r row; do
		grep -qxF -- "$row" "$TEST_ROOT/app.rows" || { echo "Missing in the app: $row"; cat "$TEST_ROOT/app.rows"; return 1; }
	done <"$TEST_ROOT/shell.rows"
}

@test "the details of the shell open the screen of the app, and Apply there starts the sync" {
	unset ENGRAMMA_VERBOSE
	run_in_terminal 140 'd\n\033[D\033[Dn\n' 'stty rows 40; timeout 12 "$SYNC" --color never sync demo'
	[ "$status" -eq 0 ]
	[[ "$output" == *"[d] details"*"Sync preview"*"Summary"*"Apply sync to demo"*"[d] details"*"Nothing changed"* ]]
	[ ! -e "$WORKSPACE/alpha" ]
	export TEST_ROOT
	run env -u CI TERM=xterm-256color SHELL=/bin/bash bash -c '
		wait_for() { for ((i = 0; i < 150; i++)); do grep -q "$1" "$TEST_ROOT/frame" 2>/dev/null && sleep 0.2 && return; sleep 0.1; done; }
		{
			wait_for "no · "; printf "d\n"
			wait_for "Summary"; printf "\033[C\n"
			wait_for "close"; printf "d\n"
			wait_for "demo/alpha · Cloned"; printf "\033"
		} | timeout 25 script -qefc "stty rows 40 cols 140; \"$SYNC\" --color never sync demo" "$TEST_ROOT/frame"'
	[ "$status" -eq 0 ]
	[ -d "$WORKSPACE/alpha/.git" ]
	[[ "$output" == *"Sync results"*"cloned"*"2 repos"*"[d] details · [Enter] close"*"What changed"*"demo/alpha · Cloned"* ]]
}

@test "a short sync names every problem with its next step and never waits after --yes" {
	unset ENGRAMMA_VERBOSE
	"$SYNC" sync demo --yes >/dev/null
	git -C "$WORKSPACE/alpha" remote set-url origin "$(remote_path beta)"
	echo draft >"$WORKSPACE/beta/draft.txt"
	run_in_terminal 110 '' 'timeout 12 "$SYNC" --color never sync demo --yes'
	[ "$status" -eq 1 ]
	[[ "$output" == *"to fix"*"1 problem"*"demo/alpha"*"different origin"*"> eng repair demo alpha"*"1 problem to solve"*"Every detail: eng log"* ]]
	[[ "$output" != *"[Enter] close"* ]]
	run "$SYNC" sync demo --yes
	[[ "$output" == *"WORKSPACE"* && "$output" != *"Every detail"* ]]
	run_in_terminal 110 '' 'timeout 12 "$SYNC" sync demo --dry-run --plain'
	[[ "$output" == *"1. Receive the archive"* ]]
}

short_sync() {
	run_in_terminal 110 "${2:-}" "stty rows 40; timeout 15 \"\$SYNC\" --color never sync $1"
	output="${output//$'\r'/}"
}

@test "a short sync always says why the archive was not saved or sent" {
	unset ENGRAMMA_VERBOSE
	"$SYNC" sync demo --yes >/dev/null
	# A secret in a note.
	printf '%s%s\nx\n' '-----BEGIN ' 'OPENSSH PRIVATE KEY-----' >"$NOTES/docs/key.md"
	short_sync 'demo --yes'
	[ "$status" -eq 1 ]
	[[ "$output" == *"to fix"*"archive"*"Cannot commit workspace context"*"key.md"* && "$output" != *"nothing"* ]]
	rm "$NOTES/docs/key.md"
	git -C "$ENGRAMMA_DIR" reset -q
	# New commits on both sides.
	publish 'echo theirs >>workspaces/demo/docs/other.md'
	git -C "$ENGRAMMA_DIR" commit -q --allow-empty -m ours
	short_sync 'demo --yes'
	[ "$status" -eq 1 ]
	[[ "$output" == *"to fix"*"Both sides changed: nothing was sent"*"Align them with"* && "$output" != *"nothing    changed"* ]]
	short_sync demo 'y\nd\n'
	[[ "$output" == *"[d] details · [Enter] close"* ]]
	# The remote does not answer.
	git -C "$ENGRAMMA_DIR" reset -q --hard '@{upstream}'
	git -C "$ENGRAMMA_DIR" commit -q --allow-empty -m waiting
	mv "$TEST_ROOT/archive.git" "$TEST_ROOT/away.git"
	short_sync 'demo --yes'
	[ "$status" -eq 1 ]
	[[ "$output" == *"to fix"*"receive and push not confirmed"* ]]
	mv "$TEST_ROOT/away.git" "$TEST_ROOT/archive.git"
	# A merge that Git still waits for.
	git -C "$ENGRAMMA_DIR" rev-parse HEAD >"$ENGRAMMA_DIR/.git/MERGE_HEAD"
	short_sync 'demo --yes'
	[ "$status" -eq 1 ]
	[[ "$output" == *"to fix"*"Pending merge in the archive"* ]]
}

@test "the short plan names an unreadable workspace and the other changes of this computer" {
	unset ENGRAMMA_VERBOSE
	"$SYNC" sync demo --yes >/dev/null
	mkdir -p "$ENGRAMMA_DIR/workspaces/broken"
	echo 'location = 3' >"$ENGRAMMA_DIR/workspaces/broken/workspace.toml"
	short_sync '--dry-run'
	[[ "$output" == *"to fix"*"1 problem"*"broken"*"workspace.toml, line 1"* && "$output" != *"not here"*"broken"*"to fix"* && "$output" != *"to read"* ]]
	short_sync '--yes'
	[ "$status" -eq 1 ]
	[[ "$output" == *"to fix"*"1 problem"*"broken"*"workspace.toml, line 1"* && "$output" != *"to read"* ]]
	short_sync "demo --path $TEST_ROOT/elsewhere --dry-run"
	[[ "$output" == *"to read"*"remember"*"elsewhere for this workspace"* ]]
}

@test "a sync that cannot start offers the repair of the app" {
	unset ENGRAMMA_VERBOSE
	"$SYNC" sync demo --yes >/dev/null
	git -C "$WORKSPACE/alpha" remote set-url origin "$(remote_path beta)"
	short_sync 'demo --repo alpha' '\n'
	[ "$status" -eq 1 ]
	[[ "$output" == *"different origin"*"Sync cannot start."*"[d] details · [Enter] close"* ]]
	short_sync 'demo --repo alpha' 'd\n\033[D\033[D'
	[[ "$output" == *"Fix address of demo/alpha"* ]]
}

@test "the branches deleted by --prune are not counted as links" {
	unset ENGRAMMA_VERBOSE
	"$SYNC" sync demo --yes >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/one
	short_sync 'demo --yes --prune'
	[ "$status" -eq 0 ]
	[[ "$output" == *"deleted"*"1 branch"* && "$output" != *"linked"* ]]
}

@test "sending the commits after a sync does not hide a refused note" {
	unset ENGRAMMA_VERBOSE
	export TEST_ROOT
	"$SYNC" sync --yes >/dev/null
	"$SYNC" sync demo --yes >/dev/null
	printf '%s%s\nx\n' '-----BEGIN ' 'OPENSSH PRIVATE KEY-----' >"$NOTES/docs/key.md"
	echo "New rule" >>"$SHARED/claude/CLAUDE.md"
	printf '#!/bin/sh\n[ -e "%s/open" ]\n' "$TEST_ROOT" >"$TEST_ROOT/archive.git/hooks/pre-receive"
	chmod +x "$TEST_ROOT/archive.git/hooks/pre-receive"
	run env -u CI TERM=xterm-256color SHELL=/bin/bash bash -c '
		wait_for() { for ((i = 0; i < 150; i++)); do grep -q "$1" "$TEST_ROOT/frame" 2>/dev/null && sleep 0.3 && return; sleep 0.1; done; }
		{
			wait_for "no · "; printf "y\n"
			wait_for "close"; touch "$TEST_ROOT/open"; printf "d\n"
			wait_for "Send recorded commits"; printf "p"
			wait_for "Send the commits of run"; printf "\033[C\n"
			wait_for "push confirmed"; sleep 0.5; printf "\033"
		} | timeout 30 script -qefc "stty rows 40 cols 150; \"$SYNC\" --color never sync" "$TEST_ROOT/frame"'
	[[ "$output" == *"not sent"*"Cannot commit workspace context"* ]]
	local after="${output##*Send the commits of run}"
	[[ "$after" == *"sent"*"to fix"*"1 problem"*"Cannot commit workspace context"* && "$after" != *"not sent"* ]]
}

@test "the plan says that a pending merge blocks the archive" {
	unset ENGRAMMA_VERBOSE
	"$SYNC" sync demo --yes >/dev/null
	echo more >>"$NOTES/docs/guide.md"
	git -C "$ENGRAMMA_DIR" rev-parse HEAD >"$ENGRAMMA_DIR/.git/MERGE_HEAD"
	short_sync 'demo --dry-run'
	[[ "$output" == *"archive"*"blocked"*"unfinished merge"* && "$output" != *"send "* ]]
}

@test "short shared sync names the changes and puts input on a separate line" {
	unset ENGRAMMA_VERBOSE
	run_in_terminal 150 'd\ny\nd\n' 'stty rows 40; timeout 14 "$SYNC" --color never sync shared'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync plan"*"shared files"*"Apply sync to the shared files?"*"[d] details"*$'\n     > '*"Applying shared files"*"Sync results"*"shared files"* ]]
	[[ "$output" == *"Awaiting confirmation"*"Sync results"*"Applied "* ]]
	[[ "$output" != *"dry run finished"* && "$output" != *"all in place"* ]]
	[[ "$output" != *"[d] details y"* && "$output" != *$'\e[?1049h'* ]]
	[[ "$output" == *"Apply the shared files to this computer"*"CLAUDE.md"*"Sync results"*"[Enter] close"*"CLAUDE.md"* ]]
	[ -L "$HOME/.claude/CLAUDE.md" ]
}

@test "a slow shared plugin check names the phase and elapsed time" {
	unset ENGRAMMA_VERBOSE
	mkdir -p "$TEST_ROOT/bin"
	cat >"$TEST_ROOT/bin/claude" <<'STUB'
#!/bin/sh
if [ "$*" = "plugin marketplace list --json" ]; then
	sleep 6
	echo '[{"name":"team"}]'
else
	echo '[]'
fi
STUB
	chmod +x "$TEST_ROOT/bin/claude"
	export PATH="$TEST_ROOT/bin:$PATH"
	archive_table requires 'claude = ""'
	echo '{"extraKnownMarketplaces":{"team":{"autoUpdate":true}}}' >"$HOME/.claude/settings.json"
	run_in_terminal 120 'n\n' 'timeout 15 "$SYNC" --color never sync shared --timings'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Still working · Claude Code plugins and marketplaces · 5s"*"Sync plan"*"Nothing changed"* ]]
	[[ "$output" =~ Claude\ plugins[[:space:]]+([6-9][0-9]{3}|[0-9]{5,})\. ]]
}

@test "short shared sync distinguishes a repeat from partial delivery" {
	unset ENGRAMMA_VERBOSE
	short_sync 'shared --yes'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Applied "*"changes"* ]]
	short_sync 'shared --yes'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Already up to date"* && "$output" != *"Applied "* ]]
	echo more >>"$SHARED/claude/CLAUDE.md"
	rm "$HOME/.claude/CLAUDE.md"
	printf '#!/bin/sh\nexit 1\n' >"$TEST_ROOT/archive.git/hooks/pre-receive"
	chmod +x "$TEST_ROOT/archive.git/hooks/pre-receive"
	short_sync 'shared --yes'
	[ "$status" -eq 1 ]
	[[ "$output" == *"not sent"*"Applied 1 change"*"problem to solve"* ]]
	[ -L "$HOME/.claude/CLAUDE.md" ]
}
