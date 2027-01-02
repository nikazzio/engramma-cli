#!/usr/bin/env bats
# Every action of the terminal app has a command with the same effect.

load helpers

setup() {
	setup_sandbox
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
}

teardown() {
	teardown_sandbox
}

app() {
	run_in_terminal 140 "$1" 'stty rows 34; timeout 12 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
}

# Leave the Overview list and select Archive before the tested tree navigation.
from_archive() {
	app "\033[D\033[B$1"
}

wrong_origin() {
	mkdir -p "$WORKSPACE"
	git clone -q "$(remote_path alpha)" "$WORKSPACE/alpha"
	git clone -q --bare "$(remote_path alpha)" "$TEST_ROOT/fork.git"
	git -C "$WORKSPACE/alpha" remote set-url origin "$TEST_ROOT/fork.git"
}

incoming() {
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/other-computer"
	echo "from the other computer" >>"$TEST_ROOT/other-computer/workspaces/demo/docs/guide.md"
	git -C "$TEST_ROOT/other-computer" commit -qam incoming
	git -C "$TEST_ROOT/other-computer" push -q
}

@test "repair uses the registered address from the CLI and from the app" {
	wrong_origin
	local head
	head="$(git -C "$WORKSPACE/alpha" rev-parse HEAD)"
	run "$SYNC" repair demo alpha --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"This folder"*"fork.git"*"Registered"*"alpha.git"*"Preview only"* ]]
	[ "$(git -C "$WORKSPACE/alpha" remote get-url origin)" = "$TEST_ROOT/fork.git" ]
	run "$SYNC" repair demo alpha
	[ "$status" -eq 0 ]
	[ "$(git -C "$WORKSPACE/alpha" remote get-url origin)" = "$(remote_path alpha)" ]
	run "$SYNC" repair demo alpha
	[[ "$output" == *"already uses the registered address"* ]]

	git -C "$WORKSPACE/alpha" remote set-url origin "$TEST_ROOT/fork.git"
	from_archive '\033[B\033[B\033[B\n\033[Bco\033[C\n\n\033[D\033\033'
	[[ "$output" == *"different origin"*"How to solve it"*"Repair result"*"uses the registered address"* ]]
	[ "$(git -C "$WORKSPACE/alpha" remote get-url origin)" = "$(remote_path alpha)" ]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse HEAD)" = "$head" ]
}

@test "repair refuses another project and an unreachable address" {
	mkdir -p "$WORKSPACE"
	git clone -q "$(remote_path beta)" "$WORKSPACE/alpha"
	run "$SYNC" repair demo alpha
	[ "$status" -eq 1 ]
	[[ "$output" == *"share no history"*"Nothing changed"* ]]
	[ "$(git -C "$WORKSPACE/alpha" remote get-url origin)" = "$(remote_path beta)" ]
	mv "$(remote_path alpha)" "$TEST_ROOT/moved.git"
	run "$SYNC" repair demo alpha
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot be reached"* ]]
	run "$SYNC" repair demo missing
	[ "$status" -eq 2 ]
}

@test "repair reports a separate push address and applies the manifest checks of sync" {
	wrong_origin
	git -C "$WORKSPACE/alpha" config remote.origin.pushurl "$TEST_ROOT/fork.git"
	run "$SYNC" repair demo alpha
	[ "$status" -eq 0 ]
	[[ "$output" == *"Push address"*"fork.git"*"stays as it is"* ]]
	[ "$(git -C "$WORKSPACE/alpha" remote get-url --push origin)" = "$TEST_ROOT/fork.git" ]

	git init -q "$HOME/workspace/outside"
	printf '"../outside" = "%s"\n' "$(remote_path alpha)" >>"$NOTES/workspace.toml"
	run "$SYNC" repair demo ../outside
	[ "$status" -ne 0 ]
	[ -z "$(git -C "$HOME/workspace/outside" remote)" ]
	printf '[repos]\nalpha = "https://example.com/\\u001b[31mred.git"\n' >"$NOTES/workspace.toml"
	run "$SYNC" repair demo alpha
	[ "$status" -ne 0 ]
	[[ "$output" != *$'\033[31m'* ]]
}

@test "receive updates only the archive from the CLI and from the app" {
	incoming
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	run "$SYNC" receive --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 commit to receive"*"workspaces/demo/docs/guide.md"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$head" ]
	run "$SYNC" receive
	[ "$status" -eq 0 ]
	[[ "$output" == *"Received 1 commit"* ]]
	grep -q "from the other computer" "$NOTES/docs/guide.md"
	[ ! -e "$WORKSPACE" ]

	git -C "$ENGRAMMA_DIR" reset -q --hard "$head"
	from_archive 'a\n\033[C\n\033[D\033\033'
	[[ "$output" == *"Receive 1 commit"*"Received 1 commit"* ]]
	grep -q "from the other computer" "$NOTES/docs/guide.md"
	[ ! -e "$WORKSPACE" ]
}

@test "receive keeps local edits and explains a diverged archive" {
	incoming
	echo "local edit" >>"$NOTES/docs/guide.md"
	run "$SYNC" receive
	[ "$status" -eq 1 ]
	[[ "$output" == *"change files edited here"* ]]
	grep -q "local edit" "$NOTES/docs/guide.md"
	git -C "$ENGRAMMA_DIR" commit -qam local
	run "$SYNC" receive
	[ "$status" -eq 1 ]
	[[ "$output" == *"Both sides have new commits"* ]]
	grep -q "local edit" "$NOTES/docs/guide.md"
}

@test "save here only and send later give the same commits from the CLI and from the app" {
	echo one >>"$NOTES/docs/guide.md"
	run "$SYNC" save demo --no-push
	[ "$status" -eq 0 ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-list --count '@{upstream}..HEAD')" = 1 ]
	run "$SYNC" save --push-only
	[ "$status" -eq 0 ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-list --count '@{upstream}..HEAD')" = 0 ]
	run "$SYNC" save demo --no-push --require-push
	[ "$status" -eq 2 ]

	echo two >>"$NOTES/docs/guide.md"
	from_archive 'a\n\033[C\n\n\033[C\n\033[D\033\033'
	[[ "$output" == *"Not sent to"*"Sent to remote."* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" ]
	[ "$(git -C "$ENGRAMMA_DIR" log -1 --format=%s)" = "$(git -C "$ENGRAMMA_DIR" log -1 --skip=1 --format=%s)" ]
}

@test "diff --patch prints the differences that the archive review shows" {
	echo "New line" >>"$NOTES/docs/guide.md"
	printf 'First\n\033[31mred\n' >"$NOTES/docs/new.md"
	run "$SYNC" diff demo --patch
	[ "$status" -eq 0 ]
	[[ "$output" == *"workspaces/demo/docs/guide.md"*"1   guide"*"2 + New line"*"workspaces/demo/docs/new.md"*"1 + First"* ]]
	[[ "$output" != *$'\033[31mred'* ]]
	type_in_app true '\033[D\033[B' "$(shown '→ Files')" '\033[C ' "$(shown 'New line')" ' \033[D\033\033'
	[[ "$output" == *"Space Open diff"*"Space or Esc Back"* ]]
	[[ "$output" == *"2 + New line"* ]]
	mkdir -p "$ENGRAMMA_DIR/shared"
	echo rule >"$ENGRAMMA_DIR/shared/rules.md"
	run "$SYNC" diff shared --patch
	[ "$status" -eq 0 ]
	[[ "$output" == *"shared/rules.md"*"1 + rule"* ]]
}

@test "sync skips a wrong checkout and updates the others from the CLI and from the app" {
	wrong_origin
	run "$SYNC" sync demo --dry-run --json
	[[ "$output" == *'"checkout_action": "blocked"'*'"checkout_action": "clone"'* ]]
	run "$SYNC" sync --yes demo --plain
	[ "$status" -eq 1 ]
	[[ "$output" == *"different origin"*"eng repair demo alpha"* ]]
	[ -d "$WORKSPACE/beta/.git" ]
	[ ! -e "$WORKSPACE/alpha/CLAUDE.local.md" ]

	rm -rf "$WORKSPACE/beta"
	from_archive '\033[B\033[B\033[Bs\033[C\n\033[D\033\033'
	[[ "$output" == *"1 repo skipped, the rest goes on"*"Sync results"* ]]
	[ -d "$WORKSPACE/beta/.git" ]
	[ ! -e "$WORKSPACE/alpha/CLAUDE.local.md" ]
	[ "$(git -C "$WORKSPACE/alpha" remote get-url origin)" = "$TEST_ROOT/fork.git" ]
}

@test "check tells which findings a command solves, in JSON and in the app" {
	run "$SYNC" check demo --json
	[ "$status" -eq 1 ]
	[[ "$output" == *'"solved_by": "sync"'* ]]
	"$SYNC" sync --yes demo --plain >/dev/null
	run "$SYNC" check demo --json
	[[ "$output" != *'"solved_by": "sync"'* ]]
	rm -rf "$WORKSPACE/alpha"
	wrong_origin
	run "$SYNC" check demo --json
	[[ "$output" == *'"solved_by": "repair"'* ]]
}

settings_theme() {
	"$PYTHON" -c 'import json, sys; print(json.load(open(sys.argv[1]))["theme"])' "$1"
}

@test "a setting changed on both sides is chosen with the same effect from the CLI and from the app" {
	local archived="$ENGRAMMA_DIR/shared/claude/settings.json" local_file="$ENGRAMMA_CLAUDE_HOME/settings.json"
	mkdir -p "${archived%/*}"
	archive_links 'claude/settings.json ${CLAUDE_HOME}/settings.json merge'
	echo '{"theme": "dark"}' >"$archived"
	"$SYNC" sync shared --yes >/dev/null

	echo '{"theme": "blue"}' >"$archived"
	echo '{"theme": "light"}' >"$local_file"
	[ "$(solution "theme: conflict")" = "conflicts eng conflicts shared" ]
	"$SYNC" conflicts shared --keep computer "$local_file:theme"
	[ "$(settings_theme "$archived") $(settings_theme "$local_file")" = "light light" ]
	[ -z "$(solution "theme")" ]
	"$SYNC" sync shared --yes >/dev/null
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain shared)" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" ]

	echo '{"theme": "blue"}' >"$archived"
	echo '{"theme": "night"}' >"$local_file"
	from_archive '\033[B\033[Bc/theme\tvc\033[C\n\033[D\033[D\033\033'
	[[ "$output" == *"Choose version"*"Archive"*"This computer"*'- "blue"'*'+ "night"'*"Kept the version from this computer"*"No conflicts left"* ]]
	[ "$(settings_theme "$archived") $(settings_theme "$local_file")" = "night night" ]
	[ -z "$(solution "theme")" ]
}

@test "a new workspace has the same files from the CLI and from the app" {
	local location notes="$ENGRAMMA_DIR/workspaces/studio"
	for location in "" clients/studio; do
		rm -rf "$notes" "$TEST_ROOT/from-cli"
		run "$SYNC" new studio $location
		[ "$status" -eq 0 ]
		mv "$notes" "$TEST_ROOT/from-cli"
		app "nstudio\n$location\n\033[C\n\033\033"
		[[ "$output" == *"New workspace"*"[ Create workspace"*"Dashboard › studio"*"Workspace added. Next step: Add repository"* ]]
		[[ "$output" == *"~/workspace/${location:-studio}"* ]]
		diff -r "$TEST_ROOT/from-cli" "$notes"
	done
	[ ! -e "$HOME/workspace/clients" ]
}

@test "a repository is registered with the same line from the CLI and from the app" {
	local branch url="git@github.com:example/gamma.git"
	cp "$NOTES/workspace.toml" "$TEST_ROOT/before"
	for branch in "" develop; do
		cp "$TEST_ROOT/before" "$NOTES/workspace.toml"
		run "$SYNC" add demo "$url" $branch
		[ "$status" -eq 0 ]
		cp "$NOTES/workspace.toml" "$TEST_ROOT/from-cli"
		cp "$TEST_ROOT/before" "$NOTES/workspace.toml"
		from_archive "\033[B\033[B\033[B+$url\n$branch\n\033[C\n\033\033"
		[[ "$output" == *"demo › Add repository"*"[ Add repository"*"Dashboard › demo › gamma"*"Repository added. Next step: Sync"* ]]
		cmp "$TEST_ROOT/from-cli" "$NOTES/workspace.toml"
	done
	[ "$(tail -n 1 "$NOTES/workspace.toml")" = "gamma = { url = \"$url\", branch = \"develop\" }" ]
	[ ! -e "$WORKSPACE" ]
}

@test "update installs the same release from the CLI and from the app" {
	fake_releases
	cp -a "$PROGRAM" "$TEST_ROOT/installed"
	run "$PROGRAM/bin/eng" update --yes
	[ "$status" -eq 0 ]
	[[ "$output" == *"Downloading $PUBLISHED_VERSION"*"Verifying $PUBLISHED_VERSION"*"Unpacking $PUBLISHED_VERSION"*"Installing $PUBLISHED_VERSION"* ]]
	mv "$PROGRAM" "$TEST_ROOT/from-cli"
	mv "$TEST_ROOT/installed" "$PROGRAM"
	SYNC="$PROGRAM/bin/eng"
	from_archive '/Update\n\033[C\n\n'
	[[ "$output" == *"Installed"*"$INSTALLED_VERSION"*"Latest"*"$PUBLISHED_VERSION"*"[ Install $PUBLISHED_VERSION"*"Downloading $PUBLISHED_VERSION"*"Verifying $PUBLISHED_VERSION"*"Unpacking $PUBLISHED_VERSION"* ]]
	[[ "$output" == *"Updated Engramma to $PUBLISHED_VERSION"*"eng app"*"fix stale list (closes #27)"*$'\e[?1049l'* ]]
	diff -r "$TEST_ROOT/from-cli" "$PROGRAM"
}

@test "the command list of the app gives the same clone as the button and the CLI" {
	local keys
	for keys in s ':sync demo/alpha\n'; do
		rm -rf "$WORKSPACE"
		from_archive "\033[B\033[B\033[B\n\033[B$keys\033[C\n\033[D\033\033"
		[[ "$output" == *"Sync preview"*"[ Apply sync to demo/alpha"*"Sync results"* ]]
		[ -d "$WORKSPACE/alpha/.git" ]
		[ ! -e "$WORKSPACE/beta" ]
		git -C "$WORKSPACE/alpha" rev-parse HEAD >>"$TEST_ROOT/heads"
	done
	rm -rf "$WORKSPACE"
	run "$SYNC" sync demo --repo alpha --yes
	git -C "$WORKSPACE/alpha" rev-parse HEAD >>"$TEST_ROOT/heads"
	[ "$(sort -u "$TEST_ROOT/heads" | wc -l)" -eq 1 ]
}

@test "the finished branches go away with the same answer from the CLI and from the app" {
	"$SYNC" sync demo --yes >/dev/null
	finish() { git -C "$WORKSPACE/alpha" branch issue/one; git -C "$WORKSPACE/beta" branch issue/two; }
	left() { git -C "$WORKSPACE/alpha" branch --list 'issue/*'; git -C "$WORKSPACE/beta" branch --list 'issue/*'; }
	finish
	run_in_terminal 110 'y\n' 'timeout 12 "$SYNC" sync demo --yes --plain'
	[ "$status" -eq 0 ]
	[ -z "$(left)" ]
	finish
	from_archive '\033[B\033[B\033[Bs\033[C\n\n\033[C\n\033[D\033[D\033\033'
	[[ "$output" == *"Finished branches"*"2 selected"*"Confirm branch cleanup"*"Delete 2 branches"*"Sync results"*"2 local branches deleted"* ]]
	[ -z "$(left)" ]
}

@test "everything is saved with the same commits from the CLI and from the app" {
	mkdir -p "$ENGRAMMA_DIR/workspaces/away" "$ENGRAMMA_DIR/shared"
	echo '# Away' >"$ENGRAMMA_DIR/workspaces/away/workspace.toml"
	edit() {
		echo "$1" >>"$NOTES/docs/guide.md"
		echo "$1" >>"$ENGRAMMA_DIR/workspaces/away/README.md"
		echo "$1" >>"$ENGRAMMA_DIR/shared/notes.md"
	}
	messages() { git -C "$TEST_ROOT/archive.git" log -3 --format=%s; }
	local before cli
	before="$(git -C "$TEST_ROOT/archive.git" rev-list --count HEAD)"
	edit one
	run "$SYNC" save -n
	[[ "$output" == *"commit 4 files in 3 commits, one for each part"*"push 3 commits"*"Nothing changed"* ]]
	"$SYNC" save
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
	cli="$(messages)"
	[[ "$cli" == *"docs(demo)"* && "$cli" == *"docs(away)"* && "$cli" == *"chore(shared)"* ]]
	edit two
	from_archive 'a\033[B\n\033[C\n\033[D\033\033'
	[[ "$output" == *"Save everything and send"*"3 commits in the private archive"*"Saved on this computer and sent"* ]]
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
	[ "$(messages)" = "$cli" ]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-list --count HEAD)" -eq "$((before + 6))" ]
}

@test "save without a name leaves the other files of the archive and says so" {
	echo note >>"$NOTES/docs/guide.md"
	echo mine >"$ENGRAMMA_DIR/private.txt"
	run "$SYNC" save --no-push
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 file outside the workspaces and the shared files: commit them with Git"*"docs(demo)"*"not sent"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" status --porcelain)" = "?? private.txt" ]
	run "$SYNC" save
	[[ "$output" == *"nothing to save in the archive"*"1 commit already saved"*"pushed"* ]]
	run "$SYNC" save ""
	[ "$status" -eq 2 ]
	run bash -c 'echo more >>"$1/docs/guide.md"; "$SYNC" save --json' _ "$NOTES"
	[ "$("$PYTHON" -c 'import json,sys; d=json.load(sys.stdin); print(d["commits"] == [d["commit"]], d["to_send"])' <<<"$output")" = "True 0" ]
}

@test "a part that is refused does not hold the others, from the CLI and from the app" {
	mkdir -p "$ENGRAMMA_DIR/workspaces/away" "$ENGRAMMA_DIR/shared"
	echo '# Away' >"$ENGRAMMA_DIR/workspaces/away/workspace.toml"
	"$SYNC" save >/dev/null
	edit() {
		echo "$1" >>"$ENGRAMMA_DIR/workspaces/away/README.md"
		echo "$1" >>"$ENGRAMMA_DIR/shared/notes.md"
	}
	printf '%s%s\nx\n' '-----BEGIN ' 'OPENSSH PRIVATE KEY-----' >"$NOTES/docs/key.md"
	edit one
	run "$SYNC" save
	[ "$status" -eq 1 ]
	[[ "$output" == *"commit of demo failed. The other parts are saved and sent"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" status --porcelain)" = "A  workspaces/demo/docs/key.md" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" ]
	edit two
	from_archive 'a\033[B\n\033[C\n\033[D\033\033'
	[[ "$output" == *"commit of demo failed: "*"key.md"* && "$output" != *"not sent to"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" status --porcelain)" = "A  workspaces/demo/docs/key.md" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" ]
}

@test "the complete save covers a workspace removed with Git and refuses a pending merge" {
	mkdir -p "$ENGRAMMA_DIR/workspaces/away"
	echo '# Away' >"$ENGRAMMA_DIR/workspaces/away/workspace.toml"
	"$SYNC" save >/dev/null
	git -C "$ENGRAMMA_DIR" rm -rq workspaces/away
	echo more >>"$NOTES/docs/guide.md"
	run "$SYNC" save
	[ "$status" -eq 0 ]
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
	git -C "$ENGRAMMA_DIR" rev-parse HEAD >"$ENGRAMMA_DIR/.git/MERGE_HEAD"
	echo again >>"$NOTES/docs/guide.md"
	for option in "" -n; do
		# shellcheck disable=SC2086 # no option at all the first time
		run "$SYNC" save $option
		[ "$status" -eq 1 ]
		[[ "$output" == *"unfinished merge"* && "$output" != *fatal* ]]
	done
}

@test "Ctrl+C during a complete save stops before the other parts and the push" {
	command -v script >/dev/null || skip "script not installed"
	mkdir -p "$ENGRAMMA_DIR/workspaces/away" "$ENGRAMMA_DIR/shared"
	echo '# Away' >"$ENGRAMMA_DIR/workspaces/away/workspace.toml"
	echo rule >"$ENGRAMMA_DIR/shared/notes.md"
	echo more >>"$NOTES/docs/guide.md"
	export TEST_ROOT
	printf '#!/bin/sh\ntouch "$TEST_ROOT/committing"\nsleep 5\n' >"$ENGRAMMA_DIR/.git/hooks/commit-msg"
	chmod +x "$ENGRAMMA_DIR/.git/hooks/commit-msg"
	local before
	before="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	run env -u CI TERM=xterm-256color SHELL=/bin/bash bash -c '
		{
			for ((i = 0; i < 100; i++)); do [ -e "$TEST_ROOT/committing" ] && break; sleep 0.1; done
			sleep 0.3; printf "\003"; sleep 1
		} | timeout 20 script -qec "\"$SYNC\" save" /dev/null'
	[ "$status" -eq 130 ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$before" ]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$before" ]
	[[ "$output" != *"commit of"* && "$output" != *"pushed"* ]]
}

@test "Ctrl+C while a complete save sends is an interruption, also with a refused part" {
	command -v script >/dev/null || skip "script not installed"
	mkdir -p "$ENGRAMMA_DIR/shared" "$TEST_ROOT/slow"
	printf '%s%s\nx\n' '-----BEGIN ' 'OPENSSH PRIVATE KEY-----' >"$NOTES/docs/key.md"
	export TEST_ROOT STEP
	REAL_GIT="$(command -v git)"
	export REAL_GIT
	# Waits at one step, once the shared files are committed.
	cat >"$TEST_ROOT/slow/git" <<-'EOF'
		#!/bin/sh
		case " $* " in
		*" commit "*) "$REAL_GIT" "$@"; code=$?; [ $code -ne 0 ] || touch "$TEST_ROOT/committed"; exit $code ;;
		*"$STEP"*) [ ! -e "$TEST_ROOT/committed" ] || { touch "$TEST_ROOT/waiting"; sleep 5; } ;;
		esac
		exec "$REAL_GIT" "$@"
	EOF
	chmod +x "$TEST_ROOT/slow/git"
	local before
	before="$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)"
	for STEP in " push " "@{upstream}"; do
		for refused in yes no; do
			[ "$refused" = yes ] || {
				git -C "$ENGRAMMA_DIR" rm -q --cached --ignore-unmatch workspaces/demo/docs/key.md
				rm -f "$NOTES/docs/key.md"
			}
			[ "$refused" = no ] || printf '%s%s\nx\n' '-----BEGIN ' 'OPENSSH PRIVATE KEY-----' >"$NOTES/docs/key.md"
			echo more >>"$ENGRAMMA_DIR/shared/notes.md"
			rm -f "$TEST_ROOT/waiting" "$TEST_ROOT/committed"
			run env -u CI TERM=xterm-256color SHELL=/bin/bash PATH="$TEST_ROOT/slow:$PATH" bash -c '
				{
					for ((i = 0; i < 100; i++)); do [ -e "$TEST_ROOT/waiting" ] && break; sleep 0.1; done
					sleep 0.3; printf "\003"; sleep 1
				} | timeout 20 script -qec "\"$SYNC\" save" /dev/null'
			echo "$STEP refused=$refused: $status $output"
			[ -e "$TEST_ROOT/waiting" ]
			[ "$status" -eq 130 ]
			[ "$refused" = no ] || [[ "$output" == *"commit of demo failed. Interrupted before the delivery"* ]]
			[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$before" ]
		done
	done
}

@test "a refused part does not hold the commits that were waiting, nor a folder removed with Git" {
	mkdir -p "$ENGRAMMA_DIR/skills/old"
	echo skill >"$ENGRAMMA_DIR/skills/old/SKILL.md"
	"$SYNC" save >/dev/null
	echo waiting >>"$NOTES/docs/guide.md"
	"$SYNC" save --no-push >/dev/null
	printf '%s%s\nx\n' '-----BEGIN ' 'OPENSSH PRIVATE KEY-----' >"$NOTES/docs/key.md"
	run "$SYNC" save
	[ "$status" -eq 1 ]
	[[ "$output" == *"commit of demo failed. The commits that were waiting are sent"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" ]
	git -C "$ENGRAMMA_DIR" rm -q --cached workspaces/demo/docs/key.md
	rm "$NOTES/docs/key.md"
	local command
	for command in "save" "sync shared --yes"; do
		git -C "$ENGRAMMA_DIR" rm -rq skills
		# shellcheck disable=SC2086 # command and options
		"$SYNC" $command >/dev/null
		[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
		mkdir -p "$ENGRAMMA_DIR/skills/old"
		echo skill >"$ENGRAMMA_DIR/skills/old/SKILL.md"
		"$SYNC" save >/dev/null
	done
}

@test "repository review isolates the diff and requires whole archive review for a mixed save" {
	echo "alpha edit" >>"$NOTES/repo-notes/alpha.md"
	echo "workspace edit" >>"$NOTES/docs/guide.md"
	run "$SYNC" diff demo --patch
	[ "$status" -eq 0 ]
	[[ "$output" == *"workspace edit"*"alpha edit"* ]]
	type_in_app true '\033[D\033[B\033[B\033[B\033[B\n\033[B' \
		"$(shown 'REPO  demo/alpha')" '\033[C ' "$(shown 'alpha edit')" ' a\033[D\033[D\033\033'
	[[ "$output" == *"alpha edit"*"demo/alpha"*"Open whole archive"*"other files"* ]]
	[[ "$output" != *"workspace edit"* && "$output" != *"Save demo locally"* ]]
	from_archive '\033[B\033[B\033[B\n\033[Ba\n\033[D\033[D\033\033'
	[[ "$output" == *"Open whole archive"*"Save demo locally"*"docs/guide.md"*"repo-notes/alpha.md"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" diff --name-only | wc -l)" -eq 2 ]
}

# Compare managed content and inode/mtime, ignoring run logs and fetched Git metadata.
managed_state() {
	git -C "$ENGRAMMA_DIR" rev-parse HEAD
	git -C "$TEST_ROOT/archive.git" rev-parse HEAD
	git -C "$ENGRAMMA_DIR" status --porcelain
	for repo in alpha beta; do
		git -C "$WORKSPACE/$repo" rev-parse HEAD
		git -C "$WORKSPACE/$repo" status --porcelain
	done
	# A new fetch updates the two timestamps. Keep the keys in the snapshot
	# and verify the complete contents of each record separately.
	local record records="$XDG_STATE_HOME/engramma/checks/v1/repository"
	find "$ENGRAMMA_DIR" "$HOME" -name .git -prune -o -path "$XDG_STATE_HOME/engramma/logs" -prune -o \
		-path "$records/*" -type f -print -o \
		\( -type l -o -type f \) -printf '%p %i %T@ %l\n' | sort
	for record in "$records"/*; do
		grep -Eq '^\[[1-9][0-9]*,0\]$' "$record"
	done
}

@test "repeating a sync from the CLI and dashboard preserves managed files links and commits" {
	mkdir -p "$ENGRAMMA_DIR/shared/claude"
	echo rules >"$ENGRAMMA_DIR/shared/claude/CLAUDE.md"
	echo '{"theme":"light"}' >"$ENGRAMMA_DIR/shared/claude/settings.json"
	archive_links 'claude/CLAUDE.md ${CLAUDE_HOME}/CLAUDE.md' 'claude/settings.json ${CLAUDE_HOME}/settings.json merge'
	mkdir -p "$WORKSPACE"
	"$SYNC" sync --yes >/dev/null
	[ -L "$ENGRAMMA_CLAUDE_HOME/CLAUDE.md" ]
	echo "Local work" >"$WORKSPACE/alpha/draft"
	managed_state >"$TEST_ROOT/before"
	from_archive '\033[Bs\033[C\n\033[D\033\033'
	[[ "$output" == *"Sync results"*"nothing"*"changed"* ]]
	managed_state >"$TEST_ROOT/after"
	diff -u "$TEST_ROOT/before" "$TEST_ROOT/after"
	for name in shared demo; do
		run "$SYNC" sync "$name" --yes --json
		[ "$status" -eq 0 ]
		"$PYTHON" -c 'import json,sys; data=json.load(sys.stdin); assert not data["changes"] and not any(r["status"]=="done" for r in data["shared"])' <<<"$output"
		managed_state >"$TEST_ROOT/after"
		diff -u "$TEST_ROOT/before" "$TEST_ROOT/after"
	done
}

@test "Right and diff --repo show the same scoped files without changing the checkout" {
	"$SYNC" sync --yes demo >/dev/null
	echo "isolated alpha change" >"$WORKSPACE/alpha/sample.txt"
	echo "private value" >"$WORKSPACE/alpha/.env.local"
	echo "other repository" >>"$NOTES/repo-notes/beta.md"
	echo "alpha note" >>"$NOTES/repo-notes/alpha.md"
	cd "$WORKSPACE/alpha"
	local before
	before="$(git status --porcelain)"
	run "$SYNC" diff demo --repo alpha --patch
	[ "$status" -eq 0 ]
	[[ "$output" == *"Local · Code · alpha"*"Preview hidden"*"sample.txt"*"+isolated alpha change"*"Local · Archive"*"+alpha note"* ]]
	[[ "$output" != *"private value"* && "$output" != *"other repository"* ]]
	type_in_app "$(shown 'sample.txt')" '\033[C\033[B ' \
		"$(shown 'isolated alpha change')" ' \033[D\033\033'
	[[ "$output" == *"REPO  demo/alpha"*"sample.txt"*"isolated alpha change"* ]]
	[[ "$output" != *"private value"* && "$output" != *"other repository"* ]]
	[ "$(git status --porcelain)" = "$before" ]
}

@test "an up-to-date repository has no Apply button and no new commit" {
	"$SYNC" sync --yes demo >/dev/null
	cd "$WORKSPACE/alpha"
	local before
	before="$(git rev-parse HEAD)"
	app 's\n\033\033'
	[[ "$output" == *"Already up to date"*"Code and local context are up to date."* ]]
	[[ "$output" != *"Apply sync to"* ]]
	[ "$(git rev-parse HEAD)" = "$before" ]
}

@test "incoming code and outgoing archive have different directions in app and CLI" {
	"$SYNC" sync --yes demo >/dev/null
	cd "$WORKSPACE/alpha"
	git clone -qb develop "$(remote_path alpha)" "$TEST_ROOT/other"
	echo 'from upstream' >"$TEST_ROOT/other/incoming.md"
	git -C "$TEST_ROOT/other" add incoming.md
	git -C "$TEST_ROOT/other" commit -qm incoming
	git -C "$TEST_ROOT/other" push -q
	git fetch -q
	echo 'to archive' >>"$NOTES/repo-notes/alpha.md"
	git -C "$ENGRAMMA_DIR" commit -qam outgoing
	run "$SYNC" diff demo --repo alpha --patch
	[ "$status" -eq 0 ]
	[[ "$output" == *"Incoming · Code · alpha"*"incoming.md"*"+from upstream"*"Outgoing · Archive"*"+to archive"* ]]
	[ ! -e incoming.md ]
	local remote
	remote="$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)"
	app 's\033[C\n\033[D\033\033'
	[[ "$output" == *"No archive pull, commit or push."*"Summary"*"incoming.md"*"Sync results"*"updated"*"1 repo"*"demo/alpha"* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$remote" ]
	[ "$(cat incoming.md)" = 'from upstream' ]
}

@test "a matching tip still offers sync for finished branches" {
	"$SYNC" sync --yes demo >/dev/null
	cd "$WORKSPACE/alpha"
	git branch issue/done
	app 's\n\033\033'
	[[ "$output" == *"Finished branches remain"*"Apply sync to demo/alpha"* ]]
	git rev-parse --verify refs/heads/issue/done
}

@test "a matching tip from a previous fetch cannot verify an unavailable remote" {
	"$SYNC" sync --yes demo >/dev/null
	cd "$WORKSPACE/alpha"
	mv "$(remote_path alpha)" "$TEST_ROOT/unavailable.git"
	app 's\n\033\033'
	[[ "$output" == *"not compared with its remote"* ]]
	[[ "$output" != *"No new commits"* ]]
	[[ "$output" != *"Already up to date"* ]]
}

@test "Right expands the workspace before entering files and Left returns to the tree" {
	type_in_app true '\033[D\033[B\033[B\033[B\033[B\033[C' "$(shown 'Code · demo/alpha')" '\033[C\033[D\033[B\033[D\033[D\033\033'
	[[ "$output" == *"▾ > demo"*"Esc Tree"*"> alpha"*"▸ > demo"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "repository sync in the app and CLI leaves divergent archive refs, index and sibling files alone" {
	incoming
	echo local >>"$NOTES/docs/guide.md"
	git -C "$ENGRAMMA_DIR" commit -qam pending
	echo staged >>"$NOTES/repo-notes/beta.md"
	git -C "$ENGRAMMA_DIR" add workspaces/demo/repo-notes/beta.md
	echo unsaved >>"$NOTES/repo-notes/alpha.md"
	archive_state() {
		git -C "$ENGRAMMA_DIR" show-ref
		git -C "$TEST_ROOT/archive.git" show-ref
		git -C "$ENGRAMMA_DIR" ls-files --stage
		cat "$NOTES"/repo-notes/{alpha,beta}.md "$NOTES/docs/guide.md"
	}
	archive_state >"$TEST_ROOT/before"
	from_archive '\033[B\033[B\033[B\033[C\033[Bs\033[C\n\033[D\033\033'
	[[ "$output" == *"No archive pull, commit or push."*"Sync results"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	archive_state >"$TEST_ROOT/after"
	diff -u "$TEST_ROOT/before" "$TEST_ROOT/after"
	run "$SYNC" sync demo --repo alpha --yes --json
	[ "$status" -eq 0 ]
	[[ "$output" == *'"commit_created": false'* && "$output" == *'"push": "not_started"'* ]]
	[ ! -e "$WORKSPACE/beta" ]
	archive_state >"$TEST_ROOT/after"
	diff -u "$TEST_ROOT/before" "$TEST_ROOT/after"
}

@test "Last check reopens the selected finding without running another check" {
	from_archive '\033[Bc\033[B\033[Dv\033[D\033\033'
	[[ "$output" == *"Check results"*"2/"*"Last check"*"Previous results"*"2/"*"Check again"* ]]
	[ "$(find "$XDG_STATE_HOME/engramma/logs" -name '*.log' | wc -l)" -eq 1 ]
}

@test "reviewed receive stops when fetch discovers another commit" {
	incoming
	git -C "$ENGRAMMA_DIR" fetch -q
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	echo later >>"$TEST_ROOT/other-computer/workspaces/demo/docs/guide.md"
	git -C "$TEST_ROOT/other-computer" commit -qam later
	git -C "$TEST_ROOT/other-computer" push -q
	from_archive 'a\n\033[C\n\033[D\033\033'
	[[ "$output" == *"Receive 1 commit"*"Archive changed. Nothing received"*"Receive 2 commits"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$head" ]
	from_archive 'a\n\033[C\n\033[D\033\033'
	[[ "$output" == *"Received 2 commits"* ]]
	[ "$(tail -1 "$NOTES/docs/guide.md")" = later ]
}

@test "save preview and confirmation include the ninth file and beyond" {
	local i
	for i in {01..10}; do echo "$i" >"$NOTES/docs/$i.md"; done
	from_archive 'a\n\033[D\033[D\033\033'
	[[ "$output" == *"10 files"*"docs/10.md"*"10 files"*"docs/10.md"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" status --porcelain -uall | wc -l)" -eq 10 ]
}

@test "sync results keep the unrelated checkout out of the refresh and the log read-only" {
	mkdir -p "$HOME/.local/bin" "$WORKSPACE"
	git clone -q "$(remote_path beta)" "$WORKSPACE/beta"
	export REAL_GIT="$(command -v git)" WORKSPACE
	cat >"$HOME/.local/bin/git" <<'GIT'
#!/usr/bin/env bash
if [[ -d "$WORKSPACE/alpha/.git" && "$2" == "$WORKSPACE/beta" && ! -e "$TEST_ROOT/reported" ]]; then
	touch "$TEST_ROOT/unrelated"
fi
exec "$REAL_GIT" "$@"
GIT
	chmod +x "$HOME/.local/bin/git"
	type_in_app true '\033[D\033[B\033[B\033[B\033[B\n\033[B' \
		"$(shown 'REPO  demo/alpha')" 's\033[C\n' \
		"$(shown 'demo/alpha · Cloned') && touch \"\$TEST_ROOT/reported\"" 'l/abc' \
		"$(shown 'Esc Back to results')" '\033[D\033[D\033\033'
	[[ "$output" == *"demo/alpha · Cloned"*"Sync log"*"Esc Back to results"* ]]
	[[ "$output" != *"/ abc"* ]]
	[ -e "$TEST_ROOT/reported" ]
	[ ! -e "$TEST_ROOT/unrelated" ]
}

@test "Overview reviews the blocked checkout and repairs only the selected origin" {
	wrong_origin
	local head
	head="$(git -C "$WORKSPACE/alpha" rev-parse HEAD)"
	type_in_app "$(shown 'Wrong Git address')" '/alpha\no' \
		"$(shown 'Change origin?')" '\033[D' \
		"$(shown '/ alpha · 1 match' 2)" 'o\033[C\n\n' \
		"$(shown 'No matches. Esc clears the filter.')" '\033[D\033[D\033\033'
	[[ "$output" == *"Overview"*"> demo / alpha"*"Sync will skip this checkout"*"Review address"*"Repair result"* ]]
	[ "$(git -C "$WORKSPACE/alpha" remote get-url origin)" = "$(remote_path alpha)" ]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse HEAD)" = "$head" ]
	[ ! -e "$WORKSPACE/beta" ]
}

@test "Overview inspects the archive diff and restores the filtered owner without saving" {
	echo "Private patch" >>"$NOTES/repo-notes/alpha.md"
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	type_in_app "$(shown 'archive file to review')" '/alpha\n\033[C' \
		"$(shown 'Space Open diff')" ' ' \
		"$(shown 'Private patch')" ' \033[D\033[D\033[D\033\033'
	[[ "$output" == *"Overview"*"Private patch"*"/ alpha · 1 match"*"> demo / alpha"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$head" ]
	run "$SYNC" diff demo --repo alpha --patch
	[[ "$output" == *"Private patch"* ]]
}

@test "Overview filters locally and cancels a preview for the selected checkout" {
	mkdir -p "$WORKSPACE"
	use_slow_fetch 0
	type_in_app "$(shown 'Checkout missing')" '/beta\n' \
		"$(shown '/ beta · 1 match')" '\033[D\033[D\033\033'
	[ ! -e "$TEST_ROOT/slow/fetching" ]
	type_in_app "$(shown 'Checkout missing')" '/beta\ns' \
		"$(shown 'Apply sync to demo/beta')" '\033' \
		"$(shown '/ beta · 1 match' 2)" '\033[D\033[D\033\033'
	[[ "$output" == *"demo › beta › Sync preview"*"No archive pull, commit or push."*"/ beta · 1 match"*"> demo / beta"* ]]
	[ ! -e "$WORKSPACE/alpha" ]
	[ ! -e "$WORKSPACE/beta" ]
	run "$SYNC" sync demo --repo beta --dry-run --plain
	[ "$status" -eq 0 ]
	[[ "$output" == *"demo/beta"* && "$output" != *"demo/alpha"* ]]
}

@test "Overview sends the selected archive commits and leaves newer edits unsaved" {
	echo saved >>"$NOTES/docs/guide.md"
	"$SYNC" save demo --no-push
	local saved
	saved="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	echo newer >>"$NOTES/docs/guide.md"
	type_in_app "$(shown '1 commit to send')" '/commit to send\na' \
		"$(shown 'Send 1 saved commit')" '\n\033[C\n\033[D\033[D\033[D\033\033'
	[[ "$output" == *"Send 1 saved commit"*"Sent to remote."* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$saved" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$saved" ]
	[[ "$(git -C "$ENGRAMMA_DIR" diff)" == *"+newer"* ]]
}

@test "Overview rescans from the command palette after a local change" {
	wrong_origin
	type_in_app "$(shown 'Wrong Git address') && echo changed >> '$NOTES/docs/guide.md'" \
		':scan local checkouts again\n' "$(shown 'archive file to review')" '\033[D\033\033'
	[[ "$output" == *"Scan local checkouts again"*"archive file to review"* ]]
}

@test "Overview retires the repaired origin warning and keeps the previous check readable" {
	wrong_origin
	type_in_app "$(shown 'Wrong Git address')" '\nc' \
		"$(shown 'different origin')" '\033[D' \
		"$(shown 'Last check · findings')" '\033' \
		"$(shown 'Review address' 2)" 'o\033[C\n\n' \
		"$(shown 'uses the registered address' 2)" '\033[D/alpha\033[Dv' \
		"$(shown 'Previous results')" '\033[D\033\033'
	local after="${output##*uses the registered address}"
	[[ "$after" == *"Dashboard › demo › alpha"*"Previous results"*"different origin"* ]]
	[[ "$after" != *"Last check · findings"* ]]
}

@test "Overview retains a failed remote check across restarts without losing the last success" {
	"$SYNC" sync --yes demo >/dev/null
	local state="$XDG_STATE_HOME/engramma/checks/v1/repository"
	local alpha
	alpha="$(remote_path alpha)"
	git clone -qb develop "$alpha" "$TEST_ROOT/desktop"
	git -C "$TEST_ROOT/desktop" commit --allow-empty -qm incoming
	git -C "$TEST_ROOT/desktop" push -q
	run "$SYNC" check demo --repo alpha
	[[ "$output" == *"1 commit to receive"* ]]
	mv "$alpha" "$TEST_ROOT/offline.git"
	run "$SYNC" check demo --repo alpha
	[[ "$output" == *"not compared with its remote"* ]]
	grep -Eq '^\[[1-9][0-9]*,[1-9][0-9]*\]$' "$state"/*
	! grep -Ev '^\[[0-9]+,[0-9]+\]$' "$state"/*
	local before
	before="$(sha256sum "$state"/*)"
	run "$SYNC" check demo --local --repo alpha
	[[ "$output" == *"Remote check failed"*"Last successful fetch"* ]]
	[ "$(sha256sum "$state"/*)" = "$before" ]
	type_in_app "$(shown 'Check again')" '\033[D\033\033'
	[[ "$output" == *"demo / alpha"*"Remote check failed"*"Last successful fetch"* ]]
	[[ "$output" == *"Check failed · 1 commit to receive"* ]]
	[[ "$output" != *"Last successful fetch · unknown"* ]]
	[ "$(sha256sum "$state"/*)" = "$before" ]
	local size
	for size in 80x24 55x12; do
		export HEIGHT="${size#*x}"
		TEST_COLUMNS="${size%x*}" type_in_terminal 'bash -c '\''stty rows "$HEIGHT"; timeout 15 "$SYNC" --color never app'\''' \
			"$(shown 'Check again')" '\033[D\033\033'
		[ "$status" -eq 0 ]
		[[ "$output" == *"demo / alpha"*"Check failed"*"Check again"* ]]
	done
	mv "$TEST_ROOT/offline.git" "$alpha"
	run "$SYNC" check demo --repo alpha
	! grep -Eq '^\[[0-9]+,[1-9]' "$state"/*
}

@test "remote checks stay with the archive and clear only the checked repository" {
	"$SYNC" sync --yes demo >/dev/null
	local state="$XDG_STATE_HOME/engramma/checks/v1/repository"
	local alpha
	alpha="$(remote_path alpha)"
	mv "$alpha" "$TEST_ROOT/alpha-offline.git"
	mv "$(remote_path beta)" "$TEST_ROOT/beta-offline.git"
	run "$SYNC" check demo
	[ "$(grep -El '^\[[0-9]+,[1-9]' "$state"/* | wc -l)" = 2 ]
	mv "$TEST_ROOT/alpha-offline.git" "$alpha"
	run "$SYNC" check demo --repo alpha
	[ "$(grep -El '^\[[0-9]+,[1-9]' "$state"/* | wc -l)" = 1 ]
	type_in_app "$(shown 'Check again')" '\033[D\033\033'
	[[ "$output" == *"demo / beta"*"Remote check failed"* ]]
	cp -a "$ENGRAMMA_DIR" "$TEST_ROOT/other"
	ENGRAMMA_DIR="$TEST_ROOT/other" type_in_app "$(shown 'No local issues found')" '\033\033'
	[[ "$output" == *"No local issues found"* && "$output" != *"Remote check failed"* ]]
}

@test "Overview restores a private context warning and a local recheck preserves remote failures" {
	"$SYNC" sync --yes demo >/dev/null
	local state="$XDG_STATE_HOME/engramma/checks/v1"
	echo "Private example" >"$NOTES/memory/alpha/private-topic.md"
	mv "$(remote_path alpha)" "$TEST_ROOT/offline.git"
	run "$SYNC" check demo
	[[ "$output" == *"Claude Code may miss"* ]]
	grep -Eq '^\[[1-9][0-9]*,true\]$' "$state"/context/*
	! grep -rE 'private-topic|Private example|demo|alpha' "$state"
	use_slow_fetch 0
	run "$SYNC" status --verbose
	[[ "$output" == *"demo/alpha · Remote check failed"*"demo/alpha · Claude memory index needs review"* ]]
	type_in_app "$(shown 'Claude memory index needs review')" '/memory\n' \
		"$(shown 'Last context check')" '\033[D\033[D\033\033'
	[[ "$output" == *"demo / alpha"*"Claude memory index needs review"*"Last context check"* ]]
	[[ "$output" != *"Private example"* ]]
	[ ! -e "$TEST_ROOT/slow/fetching" ]
	run "$SYNC" check demo --repo beta --local
	grep -Eq '^\[[1-9][0-9]*,true\]$' "$state"/context/*
	echo '[Topic](private-topic.md)' >>"$NOTES/memory/alpha/MEMORY.md"
	run "$SYNC" check demo --repo alpha --local
	[[ "$output" != *"Claude Code may miss"* ]]
	type_in_app "$(shown 'Remote check failed')" '\033[D\033\033'
	[[ "$output" == *"Remote check failed"* && "$output" != *"Claude memory index needs review"* ]]
	[ ! -e "$TEST_ROOT/slow/fetching" ]
}

@test "an archive refresh failure survives restart until the same remote succeeds" {
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	mv "$TEST_ROOT/archive.git" "$TEST_ROOT/unavailable.git"
	run "$SYNC" receive --dry-run
	[[ "$output" == *"cannot be reached"* ]]
	type_in_app "$(shown 'Refresh archive')" '\033[D\033\033'
	[[ "$output" == *"Refresh failed"*"Refresh archive"* ]]
	[[ "$output" != *"as of just now"* ]]
	run "$SYNC" status
	[[ "$output" == *"Archive refresh failed"* && "$output" != *"all saved and sent"* ]]
	mv "$TEST_ROOT/unavailable.git" "$TEST_ROOT/archive.git"
	type_in_app "$(shown 'Refresh archive')" 'f' "$(shown 'No local issues found')" '\033\033'
	[[ "$output" == *"Refresh failed"*"No local issues found"* ]]
	type_in_app "$(shown 'No local issues found')" '\033\033'
	[[ "$output" == *"No local issues found"* && "$output" != *"Refresh failed"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$head" ]
}

@test "verbose status ignores saved checks after the checkout origin changes" {
	"$SYNC" sync --yes demo >/dev/null
	mv "$(remote_path alpha)" "$TEST_ROOT/moved.git"
	run "$SYNC" check demo --repo alpha
	[[ "$output" == *"not compared with its remote"* ]]
	git -C "$WORKSPACE/alpha" remote set-url origin "$TEST_ROOT/moved.git"
	run "$SYNC" status --verbose
	[ "$status" -eq 0 ]
	[[ "$output" == *"demo/alpha"*"Wrong Git address"* && "$output" != *"Remote check failed"* ]]
}

@test "only a remote sync preview refreshes the failed comparison of its checkout" {
	"$SYNC" sync --yes demo >/dev/null
	local alpha
	alpha="$(remote_path alpha)"
	mv "$alpha" "$TEST_ROOT/offline.git"
	run "$SYNC" check demo --repo alpha
	[[ "$output" == *"not compared with its remote"* ]]
	mv "$TEST_ROOT/offline.git" "$alpha"
	run "$SYNC" sync demo --repo alpha --dry-run --local
	[ "$status" -eq 0 ]
	run "$SYNC" status --verbose
	[[ "$output" == *"demo/alpha · Remote check failed"* ]]
	run "$SYNC" sync demo --repo alpha --dry-run
	[ "$status" -eq 0 ]
	run "$SYNC" status --verbose
	[[ "$output" != *"Remote check failed"* ]]
}
