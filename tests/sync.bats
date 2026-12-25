#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
}

teardown() {
	teardown_sandbox
}

@test "fails with an unknown workspace" {
	run "$SYNC" sync --yes unknown
	[ "$status" -eq 2 ]
	[[ "$output" == *"Unknown workspace"* ]]
}

@test "fails with an unknown option" {
	run "$SYNC" sync --yes demo --boh
	[ "$status" -eq 2 ]
	[[ "$output" == *"Unknown option"* ]]
}

@test "sets up a fresh workspace from scratch" {
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]

	[ "$(current_branch alpha)" = develop ]
	[ "$(current_branch beta)" = main ]

	[ "$(readlink "$WORKSPACE/.claude")" = "$NOTES/.claude" ]
	[ "$(readlink "$WORKSPACE/docs")" = "$NOTES/docs" ]
	[ "$(readlink "$(memory_dir_for "$WORKSPACE")")" = "$NOTES/memory/_workspace" ]
	[ "$(readlink "$(memory_dir_for "$WORKSPACE/alpha")")" = "$NOTES/memory/alpha" ]

	[ "$(cat "$WORKSPACE/alpha/CLAUDE.local.md")" = "@$NOTES/repo-notes/alpha.md" ]
	grep -qxF CLAUDE.local.md "$WORKSPACE/alpha/.git/info/exclude"
	[ ! -e "$WORKSPACE/beta/CLAUDE.local.md" ]
	[ -z "$(git -C "$WORKSPACE/alpha" status --porcelain)" ]
}

@test "a second run changes nothing" {
	"$SYNC" sync --yes demo >/dev/null
	before="$(snapshot)"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" != *"Clonato"* ]]
	[[ "$output" != *"creato"* ]]

	[ "$(snapshot)" = "$before" ]
	[ "$(grep -cxF CLAUDE.local.md "$WORKSPACE/alpha/.git/info/exclude")" -eq 1 ]
}

@test "dry run changes nothing" {
	run "$SYNC" sync demo --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"clones from"* ]]
	[[ "$output" == *"symlink to"* ]]
	[ ! -e "$WORKSPACE" ]
	[ ! -e "$ENGRAMMA_CLAUDE_HOME" ]
}

@test "check fails on a fresh machine and passes after setup" {
	run "$SYNC" check demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"to fix"* ]]
	[ ! -e "$WORKSPACE" ]

	"$SYNC" sync --yes demo >/dev/null

	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"all in place"* ]]
}

@test "never overwrites a real folder where a link should be" {
	mkdir -p "$WORKSPACE/docs"
	echo "mine" >"$WORKSPACE/docs/old.md"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"docs: local directory with 1 files engramma does not have"* ]]
	[ ! -L "$WORKSPACE/docs" ]
	[ "$(cat "$WORKSPACE/docs/old.md")" = mine ]

	run "$SYNC" check demo
	[ "$status" -eq 1 ]
}

@test "never overwrites a personal note with its own content" {
	git clone --quiet "$(remote_path alpha)" "$WORKSPACE/alpha"
	echo "my notes" >"$WORKSPACE/alpha/CLAUDE.local.md"
	echo CLAUDE.local.md >>"$WORKSPACE/alpha/.git/info/exclude"

	run "$SYNC" sync --yes demo
	[[ "$output" == *"has its own content"* ]]
	[ "$(cat "$WORKSPACE/alpha/CLAUDE.local.md")" = "my notes" ]
}

@test "the personal note imports a team AGENTS.md and detach keeps the import" {
	"$SYNC" sync --yes demo >/dev/null
	echo "team rules" >"$WORKSPACE/alpha/AGENTS.md"
	git -C "$WORKSPACE/alpha" add AGENTS.md
	git -C "$WORKSPACE/alpha" commit --quiet -m "team rules"

	run "$SYNC" check demo
	[[ "$output" == *"@import out of date"* ]]

	"$SYNC" sync --yes demo >/dev/null
	[ "$(cat "$WORKSPACE/alpha/CLAUDE.local.md")" = "$(printf '@AGENTS.md\n@%s' "$NOTES/repo-notes/alpha.md")" ]
	run "$SYNC" check demo
	[[ "$output" != *"CLAUDE.local.md coexist"* ]]

	"$SYNC" detach --yes demo >/dev/null
	[ "$(cat "$WORKSPACE/alpha/CLAUDE.local.md")" = "$(printf '@AGENTS.md\n\n%s' "$(cat "$NOTES/repo-notes/alpha.md")")" ]
	run "$SYNC" sync --yes demo
	[[ "$output" != *"has its own content"* ]]
	[ "$(cat "$WORKSPACE/alpha/CLAUDE.local.md")" = "$(printf '@AGENTS.md\n@%s' "$NOTES/repo-notes/alpha.md")" ]
}

@test "warns about a leftover CLAUDE.md in the workspace folder" {
	"$SYNC" sync --yes demo >/dev/null
	echo "# old" >"$WORKSPACE/CLAUDE.md"

	run "$SYNC" check demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"stale CLAUDE.md"* ]]
	[ -f "$WORKSPACE/CLAUDE.md" ]
}

@test "warns only once about a memory folder that should be linked" {
	"$SYNC" sync --yes demo >/dev/null
	local memory
	memory="$(memory_dir_for "$WORKSPACE/alpha")"
	rm "$memory"
	mkdir -p "$memory"
	echo "- memory" >"$memory/MEMORY.md"

	run "$SYNC" check demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"memory of alpha: local directory with files that differ from engramma's: MEMORY.md"* ]]
	[ "$(grep -c "memory of alpha" <<<"${output%%────*}")" -eq 1 ]

	run "$SYNC" sync --yes demo
	[ -d "$memory" ] && [ ! -L "$memory" ]
	[ "$(cat "$NOTES/memory/alpha/MEMORY.md")" = "- alpha memory" ]
}

@test "leaves a link pointing elsewhere untouched" {
	mkdir -p "$WORKSPACE" "$TEST_ROOT/elsewhere"
	ln -s "$TEST_ROOT/elsewhere" "$WORKSPACE/docs"

	run "$SYNC" sync --yes demo
	[[ "$output" == *"not to engramma: leaving it alone"* ]]
	[ "$(readlink "$WORKSPACE/docs")" = "$TEST_ROOT/elsewhere" ]
}

@test "skips a repo with uncommitted changes" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" switch --quiet main
	echo change >"$WORKSPACE/alpha/file.txt"

	run "$SYNC" sync --yes demo
	[[ "$output" == *"files with uncommitted changes: update skipped"* ]]
	[ "$(current_branch alpha)" = main ]
}

@test "skips a repo on a branch still in progress" {
	"$SYNC" sync --yes demo >/dev/null
	push_to_remote alpha issue/in-progress "work in progress"
	git -C "$WORKSPACE/alpha" fetch --quiet origin
	git -C "$WORKSPACE/alpha" switch --quiet issue/in-progress

	run "$SYNC" sync --yes demo
	[[ "$output" == *"branch issue/in-progress still in progress: update skipped"* ]]
	[ "$(current_branch alpha)" = issue/in-progress ]
}

@test "moves a finished branch back to develop and fast-forwards it" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" switch --quiet -c issue/finished
	push_to_remote alpha develop "new work on develop"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(current_branch alpha)" = develop ]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse HEAD)" = "$(git -C "$(remote_path alpha)" rev-parse develop)" ]
	[[ "$output" == *"issue/finished -> develop @ "*"· issue/finished merged into develop"* ]]
	[[ "$output" == *"1 branch left: eng sync demo --prune deletes it"* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/finished
}

@test "sync preserves an ignored file when the remote starts tracking the same path" {
	"$SYNC" sync --yes demo >/dev/null
	local repo="$WORKSPACE/beta" seed="$TEST_ROOT/seeds/beta" file=local-preferences.txt before
	before="$(git -C "$repo" rev-parse HEAD)"
	printf '%s\n' "$file" >>"$repo/.git/info/exclude"
	echo 'local preferences' >"$repo/$file"
	echo 'team preferences' >"$seed/$file"
	git -C "$seed" add "$file"
	git -C "$seed" commit -qm 'Track team preferences'
	git -C "$seed" push -q "$(remote_path beta)" main

	run "$SYNC" sync --yes demo --repo beta
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot update main from origin/main"* ]]
	[ "$(cat "$repo/$file")" = 'local preferences' ]
	[ "$(git -C "$repo" rev-parse HEAD)" = "$before" ]
	[ "$(git -C "$repo" rev-parse origin/main)" = "$(git -C "$seed" rev-parse HEAD)" ]
}

@test "sync preserves an ignored file when switching back to the default branch" {
	"$SYNC" sync --yes demo >/dev/null
	local repo="$WORKSPACE/beta" seed="$TEST_ROOT/seeds/beta" file=local-preferences.txt
	git -C "$repo" switch -qc finished
	printf '%s\n' "$file" >>"$repo/.git/info/exclude"
	echo 'local preferences' >"$repo/$file"
	echo 'team preferences' >"$seed/$file"
	git -C "$seed" add "$file"
	git -C "$seed" commit -qm 'Track team preferences'
	git -C "$seed" push -q "$(remote_path beta)" main
	git -C "$repo" fetch -q origin main:main

	run "$SYNC" sync --yes demo --repo beta
	[ "$status" -eq 1 ]
	[[ "$output" == *"git checkout main failed"* ]]
	[ "$(cat "$repo/$file")" = 'local preferences' ]
	[ "$(current_branch beta)" = finished ]
}

@test "uses the location to find a workspace nested in another folder" {
	sed -i '1i location = "clients/demo"' "$NOTES/workspace.toml"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ -d "$HOME/workspace/clients/demo/alpha/.git" ]
	[ "$(readlink "$HOME/workspace/clients/demo/docs")" = "$NOTES/docs" ]
	[ ! -e "$WORKSPACE" ]
}

@test "links personal files into a repo and excludes them from git" {
	mkdir -p "$NOTES/repo-files/beta"
	echo "services: {}" >"$NOTES/repo-files/beta/compose.yaml"
	echo "{}" >"$NOTES/repo-files/beta/.prettierrc.json"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(readlink "$WORKSPACE/beta/compose.yaml")" = "$NOTES/repo-files/beta/compose.yaml" ]
	[ "$(readlink "$WORKSPACE/beta/.prettierrc.json")" = "$NOTES/repo-files/beta/.prettierrc.json" ]
	[ -z "$(git -C "$WORKSPACE/beta" status --porcelain)" ]

	run "$SYNC" check demo
	[ "$status" -eq 0 ]
}

@test "never links a personal file over one versioned by the repo" {
	"$SYNC" sync --yes demo >/dev/null
	echo "services: {}" >"$WORKSPACE/beta/compose.yaml"
	git -C "$WORKSPACE/beta" add compose.yaml
	git -C "$WORKSPACE/beta" commit --quiet -m "team compose"
	mkdir -p "$NOTES/repo-files/beta"
	echo "services: {}" >"$NOTES/repo-files/beta/compose.yaml"

	run "$SYNC" sync --yes demo
	[ ! -L "$WORKSPACE/beta/compose.yaml" ]
	[ -z "$(git -C "$WORKSPACE/beta" status --porcelain)" ]
	[[ "$output" == *"compose.yaml"*"tracked in the repo"* ]]
}

@test "excludes local-only files listed for a repository" {
	sed -i "s#^beta = .*#beta = { url = \"$(remote_path beta)\", exclude = [\".env\"] }#" "$NOTES/workspace.toml"
	"$SYNC" sync --yes demo >/dev/null
	echo "SECRET=1" >"$WORKSPACE/beta/.env"

	[ -z "$(git -C "$WORKSPACE/beta" status --porcelain)" ]
	refute grep -qxF .env "$WORKSPACE/alpha/.git/info/exclude"
}

@test "links personal files before checking for uncommitted changes" {
	git clone --quiet "$(remote_path beta)" "$WORKSPACE/beta"
	mkdir -p "$NOTES/repo-files/beta"
	echo "services: {}" >"$NOTES/repo-files/beta/compose.yaml"

	run "$SYNC" sync --yes demo
	[[ "$output" != *"files with uncommitted changes: update skipped"* ]]
}

@test "any SSH server that accepts the key counts as authenticated, whatever it prints" {
	mkdir -p "$TEST_ROOT/bin"
	printf '#!/bin/sh\necho "logged in as user"\nexit 0\n' >"$TEST_ROOT/bin/ssh"
	chmod +x "$TEST_ROOT/bin/ssh"
	register_repo "remote" "git@example.test:team/remote.git"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check demo --refresh
	[[ "$output" == *"ssh example.test authenticated"* ]]

	printf '#!/bin/sh\necho "Permission denied (publickey)." >&2\nexit 255\n' >"$TEST_ROOT/bin/ssh"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check demo --refresh
	[[ "$output" == *"ssh example.test not authenticated"*"Permission denied"* ]]
}

@test "a comment at the end of a line is not part of a value" {
	sed -i 's/^beta = .*/&   # sample repo/; s/^hosts = .*/hosts = ["demo.test"]   # local site/' "$NOTES/workspace.toml"
	echo "127.0.0.1 demo.test" >"$ENGRAMMA_HOSTS_FILE"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(current_branch beta)" = main ]
}

@test "uses the main branch given for a repository" {
	push_to_remote beta release "work on release"
	sed -i "s#^beta = .*#beta = { url = \"$(remote_path beta)\", branch = \"release\" }#" "$NOTES/workspace.toml"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(current_branch beta)" = release ]

	push_to_remote beta release "altro work on release"
	run "$SYNC" sync --yes demo
	[ "$(current_branch beta)" = release ]
	[ "$(git -C "$WORKSPACE/beta" rev-parse HEAD)" = "$(git -C "$(remote_path beta)" rev-parse release)" ]
	[[ "$output" != *"still in progress: update skipped"* ]]
}

@test "warns about a missing hostname" {
	: >"$ENGRAMMA_HOSTS_FILE"

	run "$SYNC" check demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"localhost.demo.test is not in the hosts file"* ]]
}

@test "moves into engramma a Claude memory written before it was versioned" {
	"$SYNC" sync --yes demo >/dev/null
	local unversioned
	unversioned="$(memory_dir_for "$WORKSPACE/beta")"
	mkdir -p "$unversioned"
	echo "- memory" >"$unversioned/MEMORY.md"

	run "$SYNC" check demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"memory of beta: local directory in place of the symlink"* ]]

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(readlink "$unversioned")" = "$NOTES/memory/beta" ]
	[ "$(cat "$NOTES/memory/beta/MEMORY.md")" = "- memory" ]
	ls "$XDG_STATE_HOME"/engramma/backup/adopted/*/* >/dev/null
	[ ! -e "$ENGRAMMA_DIR/backup" ]
}

@test "leaves the original memory intact when its backup fails" {
	"$SYNC" sync --yes demo >/dev/null
	local unversioned
	unversioned="$(memory_dir_for "$WORKSPACE/beta")"
	mkdir -p "$unversioned" "$TEST_ROOT/bin"
	echo "original memory" >"$unversioned/MEMORY.md"
	cat >"$TEST_ROOT/bin/cp" <<'EOF'
#!/bin/bash
for arg in "$@"; do
	[[ "$arg" == */backup/adopted/* ]] && exit 1
done
exec /bin/cp "$@"
EOF
	chmod +x "$TEST_ROOT/bin/cp"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"backup failed or differs from the original"* ]]
	[ ! -L "$unversioned" ]
	[ "$(cat "$unversioned/MEMORY.md")" = "original memory" ]
	[ ! -e "$NOTES/memory/beta/MEMORY.md" ]
}

@test "rejects a memory backup that differs from its original" {
	"$SYNC" sync --yes demo >/dev/null
	local unversioned
	unversioned="$(memory_dir_for "$WORKSPACE/beta")"
	mkdir -p "$unversioned" "$TEST_ROOT/bin"
	echo "original memory" >"$unversioned/MEMORY.md"
	cat >"$TEST_ROOT/bin/cp" <<'EOF'
#!/bin/bash
/bin/cp "$@" || exit "$?"
for arg in "$@"; do
	if [[ "$arg" == */backup/adopted/* ]]; then
		echo "incomplete backup" >"$arg/MEMORY.md"
	fi
done
EOF
	chmod +x "$TEST_ROOT/bin/cp"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"backup failed or differs from the original"* ]]
	[ ! -L "$unversioned" ]
	[ "$(cat "$unversioned/MEMORY.md")" = "original memory" ]
	[ ! -e "$NOTES/memory/beta/MEMORY.md" ]
}

@test "leaves the original memory intact when copying a file fails" {
	"$SYNC" sync --yes demo >/dev/null
	local unversioned
	unversioned="$(memory_dir_for "$WORKSPACE/beta")"
	mkdir -p "$unversioned" "$TEST_ROOT/bin"
	echo "original memory" >"$unversioned/MEMORY.md"
	cat >"$TEST_ROOT/bin/cp" <<'EOF'
#!/bin/bash
for arg in "$@"; do
	[[ "$arg" != */memory/beta/MEMORY.md && "$arg" != */memory/beta/.engramma-copy-*/file ]] || exit 1
done
exec /bin/cp "$@"
EOF
	chmod +x "$TEST_ROOT/bin/cp"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"copy failed"* ]]
	[ ! -L "$unversioned" ]
	[ "$(cat "$unversioned/MEMORY.md")" = "original memory" ]
	[ -n "$(find "$XDG_STATE_HOME/engramma/backup/adopted" -name MEMORY.md -type f)" ]
}

@test "does not overwrite a file created in the destination during adoption" {
	"$SYNC" sync --yes demo >/dev/null
	local unversioned
	unversioned="$(memory_dir_for "$WORKSPACE/beta")"
	mkdir -p "$unversioned" "$TEST_ROOT/bin"
	echo "original memory" >"$unversioned/MEMORY.md"
	cat >"$TEST_ROOT/bin/cp" <<'EOF'
#!/bin/bash
for arg in "$@"; do
	if [[ "$arg" == */memory/beta/MEMORY.md ]]; then
		echo "new memory" >"$arg"
		break
	elif [[ "$arg" == */memory/beta/.engramma-copy-*/file ]]; then
		echo "new memory" >"${arg%/.engramma-copy-*}/MEMORY.md"
		break
	fi
done
exec /bin/cp "$@"
EOF
	chmod +x "$TEST_ROOT/bin/cp"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"copy failed or differs from the original"* ]]
	[ ! -L "$unversioned" ]
	[ "$(cat "$unversioned/MEMORY.md")" = "original memory" ]
	[ "$(cat "$NOTES/memory/beta/MEMORY.md")" = "new memory" ]
}

@test "restores the original memory if creating its link fails" {
	"$SYNC" sync --yes demo >/dev/null
	local unversioned
	unversioned="$(memory_dir_for "$WORKSPACE/beta")"
	mkdir -p "$unversioned" "$TEST_ROOT/bin"
	echo "original memory" >"$unversioned/MEMORY.md"
	cat >"$TEST_ROOT/bin/ln" <<'EOF'
#!/bin/bash
for arg in "$@"; do
	[[ "$arg" == */projects/*/memory ]] && exit 1
done
exec /bin/ln "$@"
EOF
	chmod +x "$TEST_ROOT/bin/ln"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"local directory restored"* || "$output" == *"local directory untouched"* ]]
	[ ! -L "$unversioned" ]
	[ "$(cat "$unversioned/MEMORY.md")" = "original memory" ]
}

@test "keeps the original memory and its backup if interrupted while linking" {
	"$SYNC" sync --yes demo >/dev/null
	local unversioned
	unversioned="$(memory_dir_for "$WORKSPACE/beta")"
	mkdir -p "$unversioned" "$TEST_ROOT/bin"
	echo "original memory" >"$unversioned/MEMORY.md"
	cat >"$TEST_ROOT/bin/ln" <<'EOF'
#!/bin/bash
for arg in "$@"; do
	if [[ "$arg" == */projects/*/memory ]]; then
		kill -TERM "$PPID"
		exit 1
	fi
done
exec /bin/ln "$@"
EOF
	chmod +x "$TEST_ROOT/bin/ln"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" sync --yes demo
	[ "$status" -ne 0 ]
	[ ! -L "$unversioned" ]
	[ "$(cat "$unversioned/MEMORY.md")" = "original memory" ]
	[ -n "$(find "$XDG_STATE_HOME/engramma/backup/adopted" -name MEMORY.md -type f)" ]
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ -L "$unversioned" ]
	[ "$(cat "$unversioned/MEMORY.md")" = "original memory" ]
}

@test "ignores memory of projects not listed in the workspace" {
	"$SYNC" sync --yes demo >/dev/null
	local other
	other="$(memory_dir_for "$WORKSPACE/other-project")"
	mkdir -p "$other"
	echo "- memory" >"$other/MEMORY.md"

	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	[[ "$output" != *"not versioned"* ]]
}

@test "does not link a workspace memory that engramma does not have" {
	rm -rf "$NOTES/memory/_workspace"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ ! -e "$(memory_dir_for "$WORKSPACE")" ]
}

@test "clones into the folder given with --path and remembers it" {
	local custom="$HOME/projects/demo"

	run "$SYNC" sync --yes demo --path "$custom"
	[ "$status" -eq 0 ]
	[ -d "$custom/alpha/.git" ]
	[ ! -e "$WORKSPACE" ]
	[ "$(readlink "$custom/docs")" = "$NOTES/docs" ]
	[ "$(readlink "$(memory_dir_for "$custom/alpha")")" = "$NOTES/memory/alpha" ]
	grep -qxF "demo $custom" "$HOME/.config/engramma/paths"

	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"~/projects/demo"* ]]
}

@test "dry run with --path does not save the folder" {
	run "$SYNC" sync demo --path "$HOME/projects/demo" --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"remember ~/projects/demo for this workspace"* ]]
	[ ! -e "$HOME/.config/engramma/paths" ]
	[ ! -e "$HOME/projects" ]
}

@test "changing --path keeps other workspaces and leaves the old folder in place" {
	echo "other /from/somewhere" >"$HOME/.config-tmp"
	mkdir -p "$HOME/.config/engramma"
	mv "$HOME/.config-tmp" "$HOME/.config/engramma/paths"
	"$SYNC" sync --yes demo --path "$HOME/old/demo" >/dev/null

	run "$SYNC" sync --yes demo --path "$HOME/new/demo"
	[[ "$output" == *"was"* ]]
	[ -d "$HOME/old/demo/alpha/.git" ]
	[ -d "$HOME/new/demo/alpha/.git" ]
	grep -qxF "other /from/somewhere" "$HOME/.config/engramma/paths"
	grep -qxF "demo $HOME/new/demo" "$HOME/.config/engramma/paths"
	[ "$(grep -c '^demo ' "$HOME/.config/engramma/paths")" -eq 1 ]
}

@test "fails when an option has no value" {
	run "$SYNC" sync --yes demo --path
	[ "$status" -eq 2 ]
	[[ "$output" == *"Missing directory after --path"* ]]
}

@test "checks only git when the workspace requires nothing else" {
	run "$SYNC" check demo
	[[ "$output" =~ "     git "\ +"[  OK  ]" ]]
	[[ "$output" != *"pnpm"* ]]
}

@test "checks the commands that a workspace requires" {
	MANIFEST="$NOTES/workspace.toml" archive_table requires 'git = ""' 'nonexistent-command = "needed for the deploy"'
	"$SYNC" sync --yes demo >/dev/null || true

	run "$SYNC" check demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"nonexistent-command not installed"* ]]
	[ "$(grep -cE "^ +git +\[  OK  \]$" <<<"$output")" -eq 1 ]
}

@test "warns without failing when node does not match .nvmrc" {
	command -v node >/dev/null || skip "node not installed"
	"$SYNC" sync --yes demo >/dev/null
	echo "v1.0.0" >"$WORKSPACE/alpha/.nvmrc"

	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha requires Node 1, but the project has Node "* ]]
	[[ "$output" == *"activate Node 1 for alpha"* ]]
}

@test "checks the Node version through mise without installing it during workspace sync" {
	"$SYNC" sync --yes demo >/dev/null
	echo 22 >"$WORKSPACE/alpha/.nvmrc"
	mkdir -p "$TEST_ROOT/bin"
	cat >"$TEST_ROOT/bin/mise" <<'EOF'
#!/bin/bash
if [[ "$1" == exec && "$PWD" == */alpha && "${MISE_AUTO_INSTALL:-}" == 0 && "${MISE_EXEC_AUTO_INSTALL:-}" == 0 ]]; then
	echo v22.23.3
fi
EOF
	chmod +x "$TEST_ROOT/bin/mise"
	unset ENGRAMMA_NO_MISE
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha: Node 22 required and available in the project"* ]]
	[[ "$output" != *"alpha requires Node 22, but"* ]]
}

@test "reports a missing optional command without failing" {
	MANIFEST="$NOTES/workspace.toml" archive_table requires 'nonexistent-command = { note = "only for the deploy", optional = true }'
	"$SYNC" sync --yes demo >/dev/null

	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"nonexistent-command missing, optional"* ]]
}

@test "reads .nvmrc files without a trailing newline" {
	command -v node >/dev/null || skip "node not installed"
	"$SYNC" sync --yes demo >/dev/null
	printf '1' >"$WORKSPACE/alpha/.nvmrc"
	printf '1' >"$WORKSPACE/beta/.nvmrc"

	run "$SYNC" check demo
	[[ "$output" == *"alpha requires Node 1"* ]]
	[[ "$output" == *"beta requires Node 1"* ]]
}

@test "reports a missing .env for variables used by personal files" {
	mkdir -p "$NOTES/repo-files/beta"
	printf 'services:\n  app:\n    environment:\n      A: "${FIRST}"\n      B: "${SECOND:-default}"\n      C: "${THIRD}"\n' >"$NOTES/repo-files/beta/compose.yaml"
	"$SYNC" sync --yes demo >/dev/null || true

	run "$SYNC" check demo
	[ "$status" -eq 1 ]
	[[ "$output" == *".env missing, needs FIRST THIRD"* ]]
	[[ "$output" != *"SECOND"* ]]

	printf 'FIRST=value\nTHIRD=\n' >"$WORKSPACE/beta/.env"
	run "$SYNC" check demo
	[ "$status" -eq 1 ]
	[[ "$output" == *".env: missing or empty variables THIRD"* ]]

	printf 'FIRST=value\nTHIRD=other\n' >"$WORKSPACE/beta/.env"
	run "$SYNC" check demo
	[[ "$output" != *".env"* ]]
}

@test "ignores variables in personal files that are not Docker Compose files" {
	mkdir -p "$NOTES/repo-files/beta/.claude"
	echo 'const x = `${index}`' >"$NOTES/repo-files/beta/.claude/example.md"
	echo 'value: ${NON_COMPOSE}' >"$NOTES/repo-files/beta/altro.yaml"
	"$SYNC" sync --yes demo >/dev/null

	run "$SYNC" check demo
	[ "$status" -eq 0 ]
}

@test "links shared skills into Claude Code during shared sync" {
	mkdir -p "$ENGRAMMA_DIR/skills/example"
	printf -- '---\nname: example\n---\n' >"$ENGRAMMA_DIR/skills/example/SKILL.md"

	run "$SYNC" sync --yes shared
	[ "$status" -eq 0 ]
	[ "$(readlink "$ENGRAMMA_CLAUDE_HOME/skills/example")" = "$ENGRAMMA_DIR/skills/example" ]

	run "$SYNC" check shared
	[ "$status" -eq 0 ]
	[[ "$output" == *"skill example -> symlink ok"* ]]
}

@test "never overwrites a real skill folder with the same name" {
	mkdir -p "$ENGRAMMA_DIR/skills/example" "$ENGRAMMA_CLAUDE_HOME/skills/example"
	echo "mine" >"$ENGRAMMA_CLAUDE_HOME/skills/example/SKILL.md"

	run "$SYNC" sync --yes shared
	[[ "$output" == *"skill example: local directory with 1 files engramma does not have"* ]]
	[ "$(cat "$ENGRAMMA_CLAUDE_HOME/skills/example/SKILL.md")" = mine ]
}

@test "reports unversioned skills without failing, unless ignored" {
	mkdir -p "$ENGRAMMA_CLAUDE_HOME/skills/mine" "$ENGRAMMA_CLAUDE_HOME/skills/tool" "$ENGRAMMA_CLAUDE_HOME/skills/folder-without-skill"
	touch "$ENGRAMMA_CLAUDE_HOME/skills/mine/SKILL.md" "$ENGRAMMA_CLAUDE_HOME/skills/tool/SKILL.md"
	echo 'ignored_skills = ["tool"]  # installed by a tool' >>"$ENGRAMMA_DIR/engramma.toml"
	"$SYNC" sync --yes shared >/dev/null

	run "$SYNC" check shared
	[ "$status" -eq 0 ]
	[[ "$output" == *"skill mine not versioned"* ]]
	[[ "$output" != *"skill tool"* ]]
	[[ "$output" != *"folder-without-skill"* ]]
}

@test "removes the link of a skill removed from engramma, and only that" {
	mkdir -p "$ENGRAMMA_DIR/skills/example" "$TEST_ROOT/elsewhere/external" "$ENGRAMMA_CLAUDE_HOME/skills"
	echo skill >"$ENGRAMMA_DIR/skills/example/SKILL.md"
	"$SYNC" sync --yes shared >/dev/null
	rm -r "$ENGRAMMA_DIR/skills/example"
	ln -s "$TEST_ROOT/elsewhere/external" "$ENGRAMMA_CLAUDE_HOME/skills/external"
	ln -s "$TEST_ROOT/elsewhere/vanished" "$ENGRAMMA_CLAUDE_HOME/skills/vanished"

	run "$SYNC" check shared
	[[ "$output" == *"skill example: is no longer in engramma, symlink left behind"* ]]
	[ -L "$ENGRAMMA_CLAUDE_HOME/skills/example" ]

	run "$SYNC" sync shared -n
	[[ "$output" == *"skill example: is no longer in engramma -> would remove the symlink"* ]]
	[ -L "$ENGRAMMA_CLAUDE_HOME/skills/example" ]

	run "$SYNC" sync --yes shared
	[ "$status" -eq 0 ]
	[[ "$output" == *"skill example: is no longer in engramma, symlink removed"* ]]
	[ ! -L "$ENGRAMMA_CLAUDE_HOME/skills/example" ]
	[ -L "$ENGRAMMA_CLAUDE_HOME/skills/external" ]
	[ -L "$ENGRAMMA_CLAUDE_HOME/skills/vanished" ]
}

engramma_links_under_home() {
	find "$HOME" -path '*/.git' -prune -o -type l -lname "$ENGRAMMA_DIR/*" -print
}

setup_full_workspace() {
	mkdir -p "$NOTES/repo-files/beta" "$ENGRAMMA_DIR/skills/example"
	echo "services: {}" >"$NOTES/repo-files/beta/compose.yaml"
	echo "skill" >"$ENGRAMMA_DIR/skills/example/SKILL.md"
	"$SYNC" setup --yes >/dev/null
	"$SYNC" sync --yes demo >/dev/null
}

@test "detach replaces every engramma link of the workspace with an independent copy" {
	setup_full_workspace

	run "$SYNC" detach --yes demo
	[ "$status" -eq 0 ]

	[ ! -L "$WORKSPACE/docs" ]
	[ "$(cat "$WORKSPACE/docs/guide.md")" = guide ]
	[ ! -L "$WORKSPACE/.claude" ]
	[ ! -L "$(memory_dir_for "$WORKSPACE/alpha")" ]
	[ "$(cat "$(memory_dir_for "$WORKSPACE/alpha")/MEMORY.md")" = "- alpha memory" ]
	[ ! -L "$WORKSPACE/beta/compose.yaml" ]
	[ "$(cat "$WORKSPACE/alpha/CLAUDE.local.md")" = "alpha note" ]
	[ -z "$(git -C "$WORKSPACE/alpha" status --porcelain)" ]
	[ -z "$(git -C "$WORKSPACE/beta" status --porcelain)" ]
	[ -L "$ENGRAMMA_CLAUDE_HOME/skills/example" ]
}

@test "after detach-all engramma can be deleted without breaking anything" {
	setup_full_workspace

	run "$SYNC" detach --yes all
	[ "$status" -eq 0 ]
	[ -z "$(engramma_links_under_home)" ]

	rm -rf "$ENGRAMMA_DIR"
	[ "$(cat "$WORKSPACE/docs/guide.md")" = guide ]
	[ "$(cat "$WORKSPACE/beta/compose.yaml")" = "services: {}" ]
	[ "$(cat "$ENGRAMMA_CLAUDE_HOME/skills/example/SKILL.md")" = skill ]
	[ "$(cat "$WORKSPACE/alpha/CLAUDE.local.md")" = "alpha note" ]
}

@test "detach with --dry-run changes nothing" {
	setup_full_workspace
	before="$(snapshot)"

	run "$SYNC" detach all --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"symlink -> copy"* ]]
	[ "$(snapshot)" = "$before" ]
}

@test "detach leaves links that do not point into engramma untouched" {
	mkdir -p "$WORKSPACE" "$TEST_ROOT/elsewhere"
	ln -s "$TEST_ROOT/elsewhere" "$WORKSPACE/docs"

	run "$SYNC" detach --yes demo
	[ "$status" -eq 0 ]
	[ "$(readlink "$WORKSPACE/docs")" = "$TEST_ROOT/elsewhere" ]
}

@test "detach is idempotent" {
	setup_full_workspace
	"$SYNC" detach --yes demo >/dev/null
	before="$(snapshot)"

	run "$SYNC" detach --yes demo
	[ "$status" -eq 0 ]
	[ "$(snapshot)" = "$before" ]
}

@test "detach refuses --check" {
	run "$SYNC" detach --yes --check demo
	[ "$status" -eq 2 ]
}

@test "detach-all refuses a workspace name, --path or --skip" {
	run "$SYNC" detach --yes all --path "$HOME/elsewhere"
	[ "$status" -eq 2 ]
	run "$SYNC" detach --yes all demo
	[ "$status" -eq 2 ]
	run "$SYNC" detach --yes all --skip alpha
	[ "$status" -eq 2 ]
}

@test "detach-all uses the folder saved for each workspace" {
	mkdir -p "$ENGRAMMA_DIR/skills/example"
	echo skill >"$ENGRAMMA_DIR/skills/example/SKILL.md"
	"$SYNC" sync --yes demo --path "$HOME/dev/demo" >/dev/null

	run "$SYNC" detach --yes all
	[ "$status" -eq 0 ]
	[ ! -L "$HOME/dev/demo/docs" ]
	[ "$(cat "$HOME/dev/demo/docs/guide.md")" = guide ]
}


@test "a workspace named alone is a read-only check of that workspace" {
	local before
	before="$(snapshot)"
	run "$SYNC" demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"demo"* ]]
	[[ "$output" != *"THIS COMPUTER"* ]]
	[ "$(snapshot)" = "$before" ]
	[ ! -e "$WORKSPACE/alpha" ]

	"$SYNC" sync --yes demo >/dev/null
	run "$SYNC" demo
	[ "$status" -eq 0 ]
}

@test "without a workspace sync and check cover the workspaces present on this computer" {
	"$SYNC" setup --yes >/dev/null
	run "$SYNC"
	[ "$status" -eq 0 ]
	[[ "$output" == *"not yet on this computer"*"eng sync demo"* ]]

	"$SYNC" sync --yes demo >/dev/null
	push_to_remote beta main "new work"
	run "$SYNC" sync --yes
	[ "$status" -eq 0 ]
	[ "$(git -C "$WORKSPACE/beta" rev-parse HEAD)" = "$(git -C "$(remote_path beta)" rev-parse main)" ]
}

@test "shows only changes and problems unless verbose" {
	"$SYNC" setup --yes >/dev/null
	"$SYNC" sync --yes demo >/dev/null
	ENGRAMMA_VERBOSE= run "$SYNC" check
	[ "$status" -eq 0 ]
	[[ "$output" != *"symlink ok"* ]]
	[[ "$output" == *"Checked this computer · 1 workspace · 2 repositories"* ]]
	[[ "$output" == *"all in place"* ]]

	ENGRAMMA_VERBOSE= run "$SYNC" check -v
	[[ "$output" == *"symlink ok"* ]]
}

@test "rejects the old options with a pointer to the help" {
	run "$SYNC" --global
	[ "$status" -eq 2 ]
	[[ "$output" == *"Unknown option: --global"* ]]
	[[ "$output" == *"eng --help"* ]]

	run "$SYNC" check demo --dry-run
	[ "$status" -eq 2 ]
}

@test "links the workspace AGENTS.md and warns about instructions too big for Codex" {
	mkdir -p "$TEST_ROOT/bin" "$ENGRAMMA_DIR/shared"
	printf '#!/bin/sh\nexit 0\n' >"$TEST_ROOT/bin/codex"
	chmod +x "$TEST_ROOT/bin/codex"
	archive_table requires 'codex = ""'
	mkdir -p "$HOME/.codex"
	printf 'project_doc_fallback_filenames = ["CLAUDE.md"]\n[features]\nshell_snapshot = false\n' >"$HOME/.codex/config.toml"
	echo "workspace rules" >"$NOTES/AGENTS.md"
	echo "@../AGENTS.md" >"$NOTES/.claude/CLAUDE.md"
	head -c 40000 /dev/zero | tr '\0' 'x' >"$TEST_ROOT/seeds/alpha/AGENTS.md"
	git -C "$TEST_ROOT/seeds/alpha" add AGENTS.md
	push_to_remote alpha develop "team instructions"

	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" sync --yes demo
	[ "$(readlink "$WORKSPACE/AGENTS.md")" = "$NOTES/AGENTS.md" ]
	[[ "$output" == *"AGENTS.md: 39 KB, over the 32 KB of project_doc_max_bytes"* ]]
	[[ "$output" != *"workspace AGENTS.md"* ]]
	[ ! -e "$WORKSPACE/alpha/AGENTS.override.md" ]

	printf 'project_doc_max_bytes = 40_000 # exact size\n[features]\nproject_doc_max_bytes = 1\n' >"$HOME/.codex/config.toml"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check demo
	[[ "$output" != *"over the"*'project_doc_max_bytes'* ]]
	printf 'project_doc_max_bytes = 39999\n' >"$HOME/.codex/config.toml"
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" check demo
	[[ "$output" == *"over the 39999 bytes of project_doc_max_bytes"* ]]
}

@test "refuses a repo listed in a folder reserved to the notes of the workspace" {
	make_remote docs main-only
	register_repo "docs" "$(remote_path docs)"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"docs"*"directory reserved for the workspace notes, repo untouched"* ]]
	[[ "$output" == *"Rename the repo directory, for example to remotes-docs"* ]]
	[ ! -e "$WORKSPACE/docs" ]
}

@test "names the repo cloned by hand where the notes should be linked, and how to move it" {
	make_remote docs main-only
	mkdir -p "$WORKSPACE"
	git clone --quiet "$(remote_path docs)" "$WORKSPACE/docs"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"docs is a git clone of $(remote_path docs), not engramma's notes: leaving it alone"* ]]
	[[ "$output" == *"mv ~/workspace/demo/docs ~/workspace/demo/remotes-docs"*"add under [repos]: remotes-docs = \"$(remote_path docs)\""* ]]
	[ -d "$WORKSPACE/docs/.git" ]
}

# The output without what changes at every run: time, quote, log.
stable_output() {
	"$SYNC" "$@" | sed -E 's/ · [0-9]+s/ · Ns/; s/(·)+ \[/· [/; /❝/d; /log: /d'
}

@test "the output does not depend on how many repos are synced at the same time" {
	for name in gamma delta; do
		make_remote "$name" main-only
		register_repo "$name" "$(remote_path "$name")"
	done
	"$SYNC" sync --yes demo >/dev/null
	push_to_remote beta main "new work su beta"
	git -C "$WORKSPACE/gamma" switch --quiet -c issue/open
	git -C "$WORKSPACE/gamma" commit --quiet --allow-empty -m "work in progress"
	local first second

	first="$(stable_output sync --yes demo -j 1)"
	git -C "$WORKSPACE/beta" reset --quiet --hard HEAD~1
	second="$(stable_output sync --yes demo --jobs 4)"
	[ "$first" = "$second" ]
	[[ "$first" == *"beta"*"main"*"->"* ]]
	[[ "$first" == *"gamma"*"issue/open"*"still in progress"* ]]

	git -C "$WORKSPACE/beta" reset --quiet --hard HEAD~1
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	echo "parallel = false  # one at a time" >"$XDG_CONFIG_HOME/engramma/config.toml"
	[ "$(stable_output sync --yes demo)" = "$first" ]
}

@test "--prune deletes the merged branches without asking" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/finished

	run "$SYNC" sync --yes demo --prune
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha: local branch issue/finished deleted"* ]]
	refute git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/finished
}

@test "each finished branch says whether it was merged or removed from the remote" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/merged
	git -C "$WORKSPACE/alpha" switch --quiet -c feat/removed
	git -C "$WORKSPACE/alpha" commit --quiet --allow-empty -m "work kept elsewhere"
	git -C "$WORKSPACE/alpha" push --quiet -u origin feat/removed
	git -C "$WORKSPACE/alpha" push --quiet origin feat/removed:feat/kept
	git -C "$WORKSPACE/alpha" switch --quiet develop
	git -C "$(remote_path alpha)" branch --quiet -D feat/removed

	run "$SYNC" sync --yes demo -v
	[ "$status" -eq 0 ]
	[[ "$output" == *"issue/merged"*"· merged into develop"* ]]
	[[ "$output" == *"feat/removed"*"· removed from the remote"* ]]
	[[ "$output" != *"feat/removed"*"commits not on the remote"* ]]
}

@test "--prune never deletes master or the default branch of the remote" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" branch master
	git -C "$WORKSPACE/alpha" branch trunk
	git -C "$WORKSPACE/alpha" branch issue/finished
	git -C "$WORKSPACE/alpha" symbolic-ref refs/remotes/origin/HEAD refs/remotes/origin/trunk

	run "$SYNC" sync --yes demo --prune
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha: local branch issue/finished deleted"* ]]
	[[ "$output" != *"master"* ]]
	[[ "$output" != *"trunk"* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/master
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/trunk
}

@test "Git diagnostics and authenticated URLs are visible only during the run" {
	mkdir -p "$TEST_ROOT/bin"
	export REAL_GIT
	REAL_GIT="$(command -v git)"
	cat >"$TEST_ROOT/bin/git" <<'EOF'
#!/bin/bash
if [[ "$1" == clone ]]; then
	echo 'private-git-diagnostic' >&2
	exit 1
fi
exec "$REAL_GIT" "$@"
EOF
	chmod +x "$TEST_ROOT/bin/git"
	register_repo alpha https://user:private-url@example.invalid/demo.git
	PATH="$TEST_ROOT/bin:$PATH" run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"private-git-diagnostic"* ]]
	run "$SYNC" log
	[ "$status" -eq 0 ]
	[[ "$output" == *"git clone failed"* ]]
	[[ "$output" != *"private-git-diagnostic"* && "$output" != *"private-url"* ]]
}

@test "names the slow repos and the failed ones in the summary" {
	register_repo "broken" "$TEST_ROOT/remotes/manca.git"

	ENGRAMMA_SLOW_REPO_SECONDS=-1 run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"failed repos  demo/broken"* ]]
	[[ "$output" =~ "slow repos  over -1s  demo/alpha "[0-9]+"s · demo/beta "[0-9]+"s" ]]
}

@test "--jobs wants a number, and --jobs and --prune work only with sync" {
	run "$SYNC" sync --yes demo -j
	[ "$status" -eq 2 ]
	[[ "$output" == *"Missing number after -j"* ]]
	run "$SYNC" sync --yes demo --jobs three
	[ "$status" -eq 2 ]
	run "$SYNC" setup --yes --prune
	[ "$status" -eq 2 ]
	[[ "$output" == *"--jobs and --prune only work with sync"* ]]
}

@test "warns about absolute paths in engramma and proposes the ~/ form" {
	echo 'Read /home/nobody-here/project/README.md, then /home/nobody-here/project/**' >"$NOTES/AGENTS.md"
	echo 'Read($HOME/x) and /home' >>"$NOTES/AGENTS.md"
	echo '{"permissions": {"allow": ["Read(/home/nobody-here/data/**)"]}}' >"$NOTES/.claude/settings.json"
	echo '- /home/nobody-here/memory' >>"$NOTES/memory/alpha/MEMORY.md"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"absolute path /home/nobody-here/project/README.md: write ~/project/README.md · does not exist here in workspaces/demo/AGENTS.md"* ]]
	[[ "$output" == *"absolute path /home/nobody-here/project: write ~/project · does not exist here"* ]]
	[[ "$output" == *"permission Read(/home/nobody-here/data/**) with a single leading /"*"write Read(~/data/**) in workspaces/demo/.claude/settings.json"* ]]
	[ "$(grep -c 'absolute path /\|single leading /' <<<"${output%%────*}")" -eq 3 ]
}

@test "a branch removed on origin with commits never pushed is preserved even with --prune" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" switch --quiet -c feat/locale
	git -C "$WORKSPACE/alpha" push --quiet -u origin feat/locale
	git -C "$WORKSPACE/alpha" commit --quiet --allow-empty -m "work never pushed"
	git -C "$WORKSPACE/alpha" switch --quiet develop
	git -C "$(remote_path alpha)" branch --quiet -D feat/locale

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha left feat/locale: commits not on the remote · git -C ~/workspace/demo/alpha log --oneline feat/locale --not --remotes=origin lists the commits of feat/locale that are on no branch of origin"* ]]
	[ "$(git -C "$WORKSPACE/alpha" log --oneline feat/locale --not --remotes=origin | wc -l)" -eq 1 ]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/feat/locale

	run "$SYNC" sync --yes demo --prune
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha left feat/locale: commits not on the remote"* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/feat/locale
}

@test "list shows the workspaces with their folder and repos, changing nothing" {
	run "$SYNC" list
	[ "$status" -eq 0 ]
	[[ "$output" == *"demo"*"not on this computer"*"alpha"* ]]
	[ ! -d "$WORKSPACE" ]

	"$SYNC" sync --yes demo >/dev/null
	run "$SYNC" list demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"* alpha"* ]]
	[[ "$output" != *"not on this computer"* ]]
}

@test "a git lock left by an interrupted operation is reported, then removed" {
	"$SYNC" sync --yes demo >/dev/null
	touch -d '-5 minutes' "$WORKSPACE/alpha/.git/index.lock" 2>/dev/null || touch -t 202001010000 "$WORKSPACE/alpha/.git/index.lock"

	run "$SYNC" check demo
	[[ "$output" == *"git lock left by an interrupted operation"* ]]
	[ -f "$WORKSPACE/alpha/.git/index.lock" ]

	run "$SYNC" sync --yes demo
	[[ "$output" == *"git lock left by an interrupted operation: removed"* ]]
	[ ! -f "$WORKSPACE/alpha/.git/index.lock" ]
}

@test "a fresh git lock is left alone" {
	"$SYNC" sync --yes demo >/dev/null
	touch "$WORKSPACE/alpha/.git/index.lock"

	run "$SYNC" sync --yes demo
	[ -f "$WORKSPACE/alpha/.git/index.lock" ]
	rm "$WORKSPACE/alpha/.git/index.lock"
}

@test "project skill is private to its repository and detachable" {
	mkdir -p "$NOTES/skills/beta/layout"
	echo "Layout" >"$NOTES/skills/beta/layout/SKILL.md"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ -L "$WORKSPACE/beta/.agents/skills/layout" ]
	[ "$(readlink "$WORKSPACE/beta/.claude/skills/layout")" = "$NOTES/skills/beta/layout" ]
	[ ! -e "$WORKSPACE/alpha/.claude/skills/layout" ]
	[ ! -e "$WORKSPACE/alpha/.agents/skills/layout" ]
	[ -z "$(git -C "$WORKSPACE/beta" status --porcelain)" ]
	run "$SYNC" detach --yes demo
	[ "$status" -eq 0 ]
	[ ! -L "$WORKSPACE/beta/.agents/skills/layout" ]
	[ ! -L "$WORKSPACE/beta/.claude/skills/layout" ]
	[ "$(cat "$WORKSPACE/beta/.claude/skills/layout/SKILL.md")" = Layout ]
	[ "$(cat "$WORKSPACE/beta/.agents/skills/layout/SKILL.md")" = Layout ]
}

@test "lists the personal files of a repo in .worktreeinclude for new worktrees" {
	mkdir -p "$NOTES/skills/alpha/layout" "$NOTES/repo-files/alpha"
	echo "Layout" >"$NOTES/skills/alpha/layout/SKILL.md"
	echo "SECRET=1" >"$NOTES/repo-files/alpha/.env"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]

	local include="$WORKSPACE/alpha/.worktreeinclude" entry
	[ "$(sed -n 2,\$p "$include")" = "$(printf '%s\n' CLAUDE.local.md .agents/skills/layout .claude/skills/layout .env)" ]
	while read -r entry; do
		[[ "$entry" == '#'* ]] || git -C "$WORKSPACE/alpha" check-ignore -q -- "$entry"
	done <"$include"
	[ -z "$(git -C "$WORKSPACE/alpha" status --porcelain)" ]
	[ ! -e "$WORKSPACE/beta/.worktreeinclude" ]
	run "$SYNC" check demo
	[ "$status" -eq 0 ]

	rm -r "$NOTES/skills/alpha" "$NOTES/repo-files/alpha"
	run "$SYNC" check demo
	[[ "$output" == *".worktreeinclude"*"out of date"* ]]
	"$SYNC" sync --yes demo >/dev/null
	[ "$(sed -n 2,\$p "$include")" = CLAUDE.local.md ]

	rm "$NOTES/repo-notes/alpha.md" "$WORKSPACE/alpha/CLAUDE.local.md"
	"$SYNC" sync --yes demo >/dev/null
	[ ! -e "$include" ]
}

@test "leaves a .worktreeinclude of the team or with its own content untouched" {
	"$SYNC" sync --yes demo >/dev/null
	echo "node_modules" >"$WORKSPACE/alpha/.worktreeinclude"
	git -C "$WORKSPACE/alpha" add -f .worktreeinclude
	git -C "$WORKSPACE/alpha" commit --quiet -m "team worktree include"
	echo ".env.local" >"$WORKSPACE/beta/.worktreeinclude"
	mkdir -p "$NOTES/repo-files/beta"
	echo "{}" >"$NOTES/repo-files/beta/.prettierrc.json"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(cat "$WORKSPACE/alpha/.worktreeinclude")" = node_modules ]
	[ "$(cat "$WORKSPACE/beta/.worktreeinclude")" = .env.local ]
	[ -z "$(git -C "$WORKSPACE/alpha" status --porcelain)" ]
}

@test "leaves a .worktreeinclude edited by hand or linked elsewhere untouched" {
	"$SYNC" sync --yes demo >/dev/null
	local include="$WORKSPACE/alpha/.worktreeinclude"
	echo "node_modules" >>"$include"
	local edited
	edited="$(cat "$include")"
	mkdir -p "$NOTES/repo-files/alpha" "$NOTES/repo-files/beta"
	echo "SECRET=1" >"$NOTES/repo-files/alpha/.env"
	echo "{}" >"$NOTES/repo-files/beta/.prettierrc.json"
	echo ".env.local" >"$TEST_ROOT/shared-include"
	ln -s "$TEST_ROOT/shared-include" "$WORKSPACE/beta/.worktreeinclude"

	run "$SYNC" sync --yes demo
	[[ "$output" == *".worktreeinclude"*"edited by hand"* ]]
	[ "$(cat "$include")" = "$edited" ]
	[ -L "$WORKSPACE/beta/.worktreeinclude" ]
	[ "$(cat "$TEST_ROOT/shared-include")" = .env.local ]
}

@test "preview and check announce a .worktreeinclude that sync would change" {
	"$SYNC" sync --yes demo >/dev/null
	local include="$WORKSPACE/alpha/.worktreeinclude" before
	before="$(cat "$include")"
	mkdir -p "$NOTES/skills/alpha/layout"
	echo "Layout" >"$NOTES/skills/alpha/layout/SKILL.md"

	run "$SYNC" sync demo --dry-run
	[[ "$output" == *".worktreeinclude"*"personal files for new worktrees"* ]]
	run "$SYNC" check demo
	[[ "$output" == *".worktreeinclude"*"out of date"* ]]
	[ "$(cat "$include")" = "$before" ]

	"$SYNC" sync --yes demo >/dev/null
	grep -qxF .agents/skills/layout "$include"
}

@test "lists only the files Engramma links and skips names Git patterns cannot match" {
	echo "own notes" >"$TEST_ROOT/own-note"
	mkdir -p "$NOTES/repo-files/beta"
	echo "{}" >"$NOTES/repo-files/beta/.prettierrc.json"
	echo "draft" >"$NOTES/repo-files/beta/#draft.md"
	echo "data" >"$NOTES/repo-files/beta/a[1].txt"
	"$SYNC" sync --yes demo >/dev/null
	cp "$TEST_ROOT/own-note" "$WORKSPACE/beta/CLAUDE.local.md"
	echo "CLAUDE.local.md" >>"$WORKSPACE/beta/.git/info/exclude"

	run "$SYNC" sync --yes demo
	[[ "$output" == *"#draft.md"*"not listed in .worktreeinclude"* ]]
	[ "$(sed -n 2,\$p "$WORKSPACE/beta/.worktreeinclude")" = .prettierrc.json ]
}

@test "interrupting parallel cloning reports the checkout already published" {
	export TEST_ROOT WORKSPACE
	mkdir -p "$TEST_ROOT/bin"
	export REAL_GIT
	REAL_GIT="$(command -v git)"
	cat >"$TEST_ROOT/bin/git" <<'GIT'
#!/bin/sh
if [ "$1" = clone ] && [ "$4" = "$TEST_ROOT/remotes/beta.git" ]; then
	touch "$TEST_ROOT/cloning-beta"
	sleep 10
fi
exec "$REAL_GIT" "$@"
GIT
	chmod +x "$TEST_ROOT/bin/git"
	export PATH="$TEST_ROOT/bin:$PATH"
	run_in_terminal 100 "" '(for i in $(seq 100); do if [ -e "$TEST_ROOT/cloning-beta" ] && [ -d "$WORKSPACE/alpha/.git" ]; then kill -INT "$(cat "$TEST_ROOT/eng.pid")"; break; fi; sleep 0.1; done) & sh -c "echo \$\$ >\"$TEST_ROOT/eng.pid\"; exec env --default-signal=INT \"$SYNC\" sync --yes demo"; echo "exit $?"'
	[[ "$output" == *"Changed"*"demo/alpha: cloned"*"Repository work remaining"*"demo/beta"* ]]
	[[ "$output" == *"exit 130"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ ! -d "$WORKSPACE/beta/.git" ]
}

@test "interrupting between repository updates reports the change and leaves the next checkout alone" {
	"$SYNC" sync --yes demo >/dev/null
	local before expected
	before="$(git -C "$WORKSPACE/beta" rev-parse HEAD)"
	push_to_remote alpha develop "update alpha"
	push_to_remote beta main "update beta"
	expected="$(git -C "$(remote_path alpha)" rev-parse develop)"
	export TEST_ROOT WORKSPACE
	mkdir -p "$TEST_ROOT/bin"
	export REAL_GIT
	REAL_GIT="$(command -v git)"
	cat >"$TEST_ROOT/bin/git" <<'GIT'
#!/bin/sh
if [ "$2" = "$WORKSPACE/alpha" ] && [ "$3" = merge ]; then
	"$REAL_GIT" "$@" || exit $?
	kill -INT "$(cat "$TEST_ROOT/eng.pid")"
	exit 0
fi
exec "$REAL_GIT" "$@"
GIT
	chmod +x "$TEST_ROOT/bin/git"
	run env PATH="$TEST_ROOT/bin:$PATH" bash -c 'echo "$$" >"$TEST_ROOT/eng.pid"; exec env --default-signal=INT "$SYNC" sync --yes demo'
	[ "$status" -eq 130 ]
	[[ "$output" == *"Changed"*"demo/alpha: develop"*"Repository work remaining"*"demo/beta"* ]]
	[[ "${output#*Repository work remaining}" != *"demo/alpha"* ]]
	[[ "$output" == *"Archive push was not started"* ]]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse HEAD)" = "$expected" ]
	[ "$(git -C "$WORKSPACE/beta" rev-parse HEAD)" = "$before" ]
	"$SYNC" sync --yes demo >/dev/null
	[ "$(git -C "$WORKSPACE/beta" rev-parse HEAD)" != "$before" ]
}

@test "a plan reads the remote while a local plan leaves the references untouched" {
	"$SYNC" sync --yes demo >/dev/null
	local before head
	before="$(git -C "$WORKSPACE/alpha" rev-parse origin/develop)"
	head="$(git -C "$WORKSPACE/alpha" rev-parse HEAD)"
	push_to_remote alpha develop "new commit"
	run "$SYNC" sync demo --dry-run --local
	[ "$status" -eq 0 ]
	[[ "$output" != *"would fast-forward develop"* ]]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse origin/develop)" = "$before" ]
	run "$SYNC" sync demo --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"would fast-forward develop by 1 commit"* ]]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse HEAD)" = "$head" ]
}

@test "a wrong origin leaves that checkout untouched while the rest of the workspace syncs" {
	mkdir -p "$WORKSPACE"
	git clone --quiet "$(remote_path beta)" "$WORKSPACE/alpha"
	git -C "$WORKSPACE/alpha" switch --quiet -c local
	local before_refs before_excludes
	before_refs="$(git -C "$WORKSPACE/alpha" show-ref)"
	before_excludes="$(cat "$WORKSPACE/alpha/.git/info/exclude")"
	push_to_remote beta main "advance the wrong remote"

	run "$SYNC" check demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"different origin"* ]]
	run "$SYNC" sync demo --dry-run
	[ "$status" -eq 1 ]
	[[ "$output" == *"different origin"* ]]
	run "$SYNC" sync --yes demo --repo alpha
	[ "$status" -eq 1 ]
	[[ "$output" == *"different origin"*"eng repair demo alpha"* ]]
	[ ! -e "$WORKSPACE/beta" ]
	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"different origin"* ]]
	run "$SYNC" sync --yes
	[ "$status" -eq 1 ]
	[ "$(current_branch alpha)" = local ]
	[ "$(git -C "$WORKSPACE/alpha" show-ref)" = "$before_refs" ]
	[ "$(cat "$WORKSPACE/alpha/.git/info/exclude")" = "$before_excludes" ]
	[ ! -e "$WORKSPACE/alpha/CLAUDE.local.md" ]
	[ -e "$WORKSPACE/docs" ]
	[ -d "$WORKSPACE/beta/.git" ]
}

@test "sync accepts a linked checkout and an origin alias proven by Git configuration" {
	mkdir -p "$WORKSPACE"
	git clone --quiet "$(remote_path alpha)" "$TEST_ROOT/primary"
	git -C "$TEST_ROOT/primary" worktree add --quiet --detach "$WORKSPACE/alpha" origin/develop
	git -C "$TEST_ROOT/primary" config "url.$(remote_path alpha).insteadOf" example:alpha
	register_repo alpha example:alpha

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ -f "$WORKSPACE/alpha/.git" ]
	[ -f "$WORKSPACE/alpha/CLAUDE.local.md" ]
	[ -d "$WORKSPACE/beta/.git" ]
}

@test "a workspace outside the selection can claim the same destinations" {
	local other="$ENGRAMMA_DIR/workspaces/other"
	mkdir -p "$WORKSPACE" "$other/docs"
	echo 'location = "demo"' >"$other/workspace.toml"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"contested destination"*demo*other* ]]
	run "$SYNC" sync --yes
	[ "$status" -eq 1 ]
	[ ! -e "$WORKSPACE/docs" ]
	[ ! -e "$WORKSPACE/alpha" ]
}

@test "nested workspaces are valid and a workspace can give up only its folder memory" {
	local other="$ENGRAMMA_DIR/workspaces/other"
	mkdir -p "$other/memory/gamma"
	printf 'location = "demo/child"\n[repos]\ngamma = "%s"\n' "$(remote_path beta)" >"$other/workspace.toml"
	printf 'repo memory\n' >"$other/memory/gamma/MEMORY.md"

	run "$SYNC" sync --yes demo other
	[ "$status" -eq 0 ]
	[ -d "$WORKSPACE/child/gamma/.git" ]

	sed -i 's#^location = .*#location = "demo"\nclaude_memory = false#' "$other/workspace.toml"
	run "$SYNC" sync --yes demo other
	[ "$status" -eq 0 ]
	[ "$(readlink "$(memory_dir_for "$WORKSPACE")")" = "$NOTES/memory/_workspace" ]
	[ "$(readlink "$(memory_dir_for "$WORKSPACE/gamma")")" = "$other/memory/gamma" ]
}

@test "a manifest received from the archive remote is validated before project changes" {
	local publisher="$TEST_ROOT/publisher"
	git init -q "$ENGRAMMA_DIR"
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$(remote_path archive)"
	git -C "$ENGRAMMA_DIR" remote add origin "$(remote_path archive)"
	git -C "$ENGRAMMA_DIR" fetch -q origin
	git -C "$ENGRAMMA_DIR" branch -q -u origin/main
	git clone -q "$(remote_path archive)" "$publisher"
	printf 'alpha = "%s"\n' "$(remote_path beta)" >>"$publisher/workspaces/demo/workspace.toml"
	git -C "$publisher" commit -qam 'duplicate repo'
	git -C "$publisher" push -q

	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"workspaces/demo/workspace.toml, line 7: duplicate key"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" log -1 --format=%s)" = 'duplicate repo' ]
	[ ! -e "$WORKSPACE" ]
}

@test "a short manifest name is not inferred from the checkout's origin name" {
	mkdir -p "$WORKSPACE"
	git clone --quiet "$(remote_path beta)" "$WORKSPACE/alpha"
	register_repo alpha origin

	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"different origin"* ]]
	[ ! -e "$WORKSPACE/alpha/CLAUDE.local.md" ]
}

@test "check reports stashes and sync keeps a detached worktree on the same commit" {
	mkdir -p "$WORKSPACE"
	git clone -q "$(remote_path alpha)" "$TEST_ROOT/primary"
	git -C "$TEST_ROOT/primary" worktree add -q --detach "$WORKSPACE/alpha" origin/develop
	local before
	git -C "$WORKSPACE/alpha" commit -q --allow-empty -m 'detached work'
	before="$(git -C "$WORKSPACE/alpha" rev-parse HEAD)"
	echo local >"$WORKSPACE/alpha/local.txt"
	git -C "$WORKSPACE/alpha" stash push -qu
	push_to_remote alpha develop update

	run "$SYNC" check demo --refresh
	[ "$status" -eq 1 ]
	[[ "$output" == *"1 stash only on this computer"* ]]
	[[ "$output" == *"detached HEAD: commits without a local or remote branch"* ]]
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"checkout left on the current commit"* ]]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse HEAD)" = "$before" ]
	[ -z "$(current_branch alpha)" ]
	[ "$(git -C "$WORKSPACE/alpha" stash list --format=%gd)" = 'stash@{0}' ]
	[ "$(git -C "$TEST_ROOT/primary" branch --show-current)" = main ]
}

@test "detach all copies memory in old positions and preserves links to other archives" {
	"$SYNC" sync --yes demo >/dev/null
	local old="$(memory_dir_for "$WORKSPACE/alpha")"
	local other="$TEST_ROOT/other/workspaces/other/memory/project"
	local foreign="$(memory_dir_for "$HOME/foreign")"
	mkdir -p "$other" "${foreign%/*}"
	ln -s "$other" "$foreign"
	"$SYNC" sync --yes demo --path "$HOME/relocated" >/dev/null

	run "$SYNC" detach --yes all
	[ "$status" -eq 0 ]
	[ ! -L "$old" ]
	[ "$(cat "$old/MEMORY.md")" = '- alpha memory' ]
	[ "$(readlink "$foreign")" = "$other" ]
	[ -z "$(find "$ENGRAMMA_CLAUDE_HOME/projects" -name memory -type l -lname "$ENGRAMMA_DIR/*")" ]
}

@test "detaching a workspace leaves the other owner's links in a shared directory" {
	local other="$ENGRAMMA_DIR/workspaces/other"
	mkdir -p "$other"
	printf 'location = "demo"\nclaude_memory = false\n[repos]\ngamma = "%s"\n' "$(remote_path beta)" >"$other/workspace.toml"
	printf '# Other workspace\n' >"$other/AGENTS.md"
	"$SYNC" sync --yes demo other >/dev/null

	run "$SYNC" detach --yes other
	[ "$status" -eq 0 ]
	[ "$(readlink "$WORKSPACE/docs")" = "$NOTES/docs" ]
	[ "$(readlink "$WORKSPACE/.claude")" = "$NOTES/.claude" ]
	[ "$(readlink "$(memory_dir_for "$WORKSPACE")")" = "$NOTES/memory/_workspace" ]
	[ ! -L "$WORKSPACE/AGENTS.md" ]
	[ "$(cat "$WORKSPACE/AGENTS.md")" = '# Other workspace' ]
}

@test "sync fast-forwards the configured branch even when a tag has the same name" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" tag develop
	local tagged="$(git -C "$WORKSPACE/alpha" rev-parse refs/tags/develop)"
	push_to_remote alpha develop "after the tag"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(git -C "$WORKSPACE/alpha" symbolic-ref HEAD)" = refs/heads/develop ]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse HEAD)" = "$(git -C "$(remote_path alpha)" rev-parse refs/heads/develop)" ]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse refs/tags/develop)" = "$tagged" ]
}

@test "a second sync accepts a relative local remote whose dot git suffix Git inferred" {
	cd "$TEST_ROOT"
	register_repo alpha remotes/alpha
	"$SYNC" sync --yes demo >/dev/null

	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	push_to_remote alpha develop "remote update"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse HEAD)" = "$(git -C "$(remote_path alpha)" rev-parse refs/heads/develop)" ]
}

@test "single repo sync previews then clones only that repo and links its context" {
	run "$SYNC" sync demo --repo alpha --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"clones from $(remote_path alpha)"* ]]
	[[ "$output" != *"clones from $(remote_path beta)"* ]]
	[ ! -e "$WORKSPACE" ]

	run "$SYNC" sync --yes demo --repo alpha
	[ "$status" -eq 0 ]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ -f "$WORKSPACE/alpha/CLAUDE.local.md" ]
	[ -L "$(memory_dir_for "$WORKSPACE/alpha")" ]
	[ ! -e "$(memory_dir_for "$WORKSPACE")" ]
	[ ! -e "$WORKSPACE/beta" ]
	[ ! -e "$WORKSPACE/docs" ]
}

@test "single repo sync rejects unknown repos and arguments outside one workspace" {
	run "$SYNC" sync --yes demo --repo missing
	[ "$status" -eq 1 ]
	[[ "$output" == *"repo 'missing' missing or invalid"* ]]
	run "$SYNC" sync --yes --repo alpha
	[ "$status" -eq 2 ]
	run "$SYNC" sync --yes shared --repo alpha
	[ "$status" -eq 2 ]
	run "$SYNC" sync --yes demo --repo alpha --path "$HOME/alternate"
	[ "$status" -eq 2 ]
	run "$SYNC" sync --yes demo --repo
	[ "$status" -eq 2 ]
	[ ! -e "$WORKSPACE" ]
}

@test "the command for a kept branch is quoted and checks only origin" {
	"$SYNC" sync --yes demo >/dev/null
	local branch='feat/$USER-work'
	git -C "$WORKSPACE/alpha" switch --quiet -c "$branch"
	git -C "$WORKSPACE/alpha" push --quiet -u origin "$branch"
	git -C "$WORKSPACE/alpha" commit --quiet --allow-empty -m "work never pushed to origin"
	git clone --quiet --bare "$(remote_path alpha)" "$TEST_ROOT/fork.git"
	git -C "$WORKSPACE/alpha" remote add fork "$TEST_ROOT/fork.git"
	git -C "$WORKSPACE/alpha" push --quiet fork "$branch"
	git -C "$WORKSPACE/alpha" switch --quiet develop
	git -C "$(remote_path alpha)" branch --quiet -D "$branch"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	local command="${output#*: commits not on the remote · }"
	command="${command%% lists the commits*}"
	[[ "$command" == 'git -C ~/workspace/demo/alpha log --oneline feat/\$USER-work --not --remotes=origin' ]]
	run bash -c "cd / && ${command/#git -C ~/git -C $HOME}"
	[ "$status" -eq 0 ]
	[[ "$output" == *"work never pushed to origin"* ]]
}

@test "Claude receives shared workspace rules directly and personal instructions survive" {
	echo '@../AGENTS.md' >"$NOTES/.claude/CLAUDE.md"
	echo 'workspace rules' >"$NOTES/AGENTS.md"
	"$SYNC" sync --yes demo >/dev/null
	[ "$(readlink "$WORKSPACE/CLAUDE.local.md")" = "$NOTES/AGENTS.md" ]
	echo 'new rules' >"$NOTES/AGENTS.md"
	[ "$(cat "$WORKSPACE/CLAUDE.local.md")" = 'new rules' ]
	echo '# no import' >"$NOTES/.claude/CLAUDE.md"
	"$SYNC" sync --yes demo >/dev/null
	[ ! -L "$WORKSPACE/CLAUDE.local.md" ]
	echo personal >"$WORKSPACE/CLAUDE.local.md"
	echo '@../AGENTS.md' >"$NOTES/.claude/CLAUDE.md"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[ "$(cat "$WORKSPACE/CLAUDE.local.md")" = personal ]
	[ "$(cat "$NOTES/AGENTS.md")" = 'new rules' ]
}

@test "Claude repository skills preserve team files and reject linked parents" {
	"$SYNC" sync --yes demo >/dev/null
	local repo="$WORKSPACE/alpha"
	mkdir -p "$repo/.claude/skills/layout" "$NOTES/skills/alpha/layout" "$TEST_ROOT/outside"
	echo team >"$repo/.claude/skills/layout/SKILL.md"
	echo private >"$NOTES/skills/alpha/layout/SKILL.md"
	git -C "$repo" add -f .claude
	git -C "$repo" commit -qm "test: team skill"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[ "$(cat "$repo/.claude/skills/layout/SKILL.md")" = team ]
	mv "$repo/.claude" "$TEST_ROOT/team"
	ln -s "$TEST_ROOT/outside" "$repo/.claude"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[ ! -e "$TEST_ROOT/outside/skills" ]
}

@test "check warns about autoMemoryDirectory without exposing the configured path" {
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	local settings="$ENGRAMMA_CLAUDE_HOME/settings.json"
	echo '{"autoMemoryDirectory":"/private/example-location"}' >"$settings"
	run "$SYNC" check --json
	[[ "$output" == *autoMemoryDirectory* ]]
	[[ "$output" != *example-location* ]]
	[ "$(cat "$settings")" = '{"autoMemoryDirectory":"/private/example-location"}' ]
}

@test "repository skills respect a whole .claude directory on first sync and upgrade" {
	local repo="$WORKSPACE/alpha" personal="$NOTES/repo-files/alpha/.claude"
	mkdir -p "$personal" "$NOTES/skills/alpha/layout"
	echo '{}' >"$personal/settings.local.json"
	echo sample >"$NOTES/skills/alpha/layout/SKILL.md"
	for pass in first existing; do
		run "$SYNC" sync --yes demo
		[ "$status" -eq 0 ]
		[ "$(readlink "$repo/.claude")" = "$personal" ]
		[ "$(cat "$repo/.claude/settings.local.json")" = '{}' ]
		[ ! -e "$personal/skills" ]
		[ -L "$repo/.agents/skills/layout" ]
		grep -Fxq .claude "$repo/.worktreeinclude"
		run grep -Fx .claude/skills/layout "$repo/.worktreeinclude"
		[ "$status" -eq 1 ]
	done
}

@test "repository skill conflicts do not add private local directories to worktreeinclude" {
	local repo="$WORKSPACE/alpha"
	"$SYNC" sync --yes demo >/dev/null
	mkdir -p "$repo/.claude/skills/layout" "$NOTES/skills/alpha/layout"
	echo local >"$repo/.claude/skills/layout/SKILL.md"
	echo archived >"$NOTES/skills/alpha/layout/SKILL.md"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[ "$(cat "$repo/.claude/skills/layout/SKILL.md")" = local ]
	run grep -Fx .claude/skills/layout "$repo/.worktreeinclude"
	[ "$status" -eq 1 ]
	grep -Fxq .agents/skills/layout "$repo/.worktreeinclude"
}

@test "removed repository skills retire only private links to missing archive directories" {
	local repo="$WORKSPACE/alpha" root="$WORKSPACE/alpha/.claude/skills"
	for skill in layout foreign tracked; do
		mkdir -p "$NOTES/skills/alpha/$skill"
		echo sample >"$NOTES/skills/alpha/$skill/SKILL.md"
	done
	"$SYNC" sync --yes demo >/dev/null
	ln -sfn "$TEST_ROOT/missing" "$root/foreign"
	git -C "$repo" add -f .claude/skills/tracked
	git -C "$repo" commit -qm "test: protect tracked link"
	mv "$NOTES/skills/alpha" "$TEST_ROOT/saved"
	run "$SYNC" sync demo --dry-run
	[[ "$output" == *"would remove broken skill link"* ]]
	[ -L "$root/layout" ]
	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[ ! -L "$root/layout" ]
	[ ! -L "$repo/.agents/skills/layout" ]
	[ "$(readlink "$root/foreign")" = "$TEST_ROOT/missing" ]
	[ -L "$root/tracked" ]
	run grep -Fx .claude/skills/layout "$repo/.worktreeinclude"
	[ "$status" -eq 1 ]
}

@test "sync without a terminal shows the plan and applies it only with --yes" {
	run "$SYNC" sync demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"Sync plan"*"clones from"*"Nothing changed. Apply this plan with --yes."* ]]
	[ ! -e "$WORKSPACE" ]
	run "$SYNC" sync shared
	[ "$status" -eq 1 ]
	[[ "$output" == *"Nothing changed"* ]]
	[ ! -L "$HOME/.local/bin/eng" ]
	run "$SYNC" sync demo --json
	[ "$status" -eq 1 ]
	[[ "$output" == *'"format": "engramma.sync-preview"'*'"exit_status": 1'*'"applied": false'*"Repeat with --yes"* ]]
	[ ! -e "$WORKSPACE" ]
	run "$SYNC" sync demo --dry-run --json
	[ "$status" -eq 0 ]
	[[ "$output" == *'"next_step": null'* ]]
	run "$SYNC" sync demo --repo beta --json --yes
	[ "$status" -eq 0 ]
	[[ "$output" == *'"format": "engramma.sync"'* ]]
	[ -d "$WORKSPACE/beta/.git" ]
	rm -rf "$WORKSPACE"
	run "$SYNC" sync demo --yes --dry-run
	[ "$status" -eq 2 ]
	run "$SYNC" sync demo --yes
	[ "$status" -eq 0 ]
	[ -d "$WORKSPACE/alpha/.git" ]
}

@test "sync in a terminal asks after the plan and changes nothing without a yes" {
	for answer in 'n\n' '\n'; do
		run_in_terminal 110 "$answer" 'timeout 8 "$SYNC" sync demo'
		[ "$status" -eq 0 ]
		[[ "$output" == *"Sync plan"*"Apply sync to demo? [y/N]"*"Nothing changed"* ]]
		[ ! -e "$WORKSPACE" ]
	done
	run_in_terminal 110 'y\n' 'timeout 8 "$SYNC" sync demo --repo alpha'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Apply sync to demo/alpha? [y/N]"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ ! -e "$WORKSPACE/beta" ]
}

@test "Ctrl+C at the confirmation stops the sync before any change" {
	export TEST_ROOT
	run_in_terminal 100 "" '(for i in $(seq 100); do if grep -q "y/N" "$TEST_ROOT/frame" 2>/dev/null; then kill -INT "$(cat "$TEST_ROOT/eng.pid")"; break; fi; sleep 0.1; done) & sh -c "echo \$\$ >\"$TEST_ROOT/eng.pid\"; exec env --default-signal=INT \"$SYNC\" sync demo" | tee "$TEST_ROOT/frame"; true'
	sleep 0.2
	run ps -p "$(cat "$TEST_ROOT/eng.pid")"
	[ "$status" -ne 0 ]
	[ ! -e "$WORKSPACE" ]
}

@test "a complete check reports new commits and says who can receive them" {
	"$SYNC" sync --yes demo >/dev/null
	export ENGRAMMA_VERBOSE=0
	push_to_remote alpha develop "new commit"
	push_to_remote beta main "new commit"
	echo draft >"$WORKSPACE/beta/draft.txt"
	run "$SYNC" check demo --local
	[[ "$output" != *"to receive"* ]]
	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 to sync"*"sync solves"*"demo/alpha"*"1 commit to receive on develop"*"eng sync demo --repo alpha"* ]]
	[[ "$output" == *"only on this computer"*"demo/beta"*"sync waits until the local files are committed"* ]]
	run "$SYNC" check demo --json
	[[ "$output" == *'"status": "planned"'*'"solved_by": "sync"'* ]]
	[ "$(current_branch alpha)" = develop ]
	mv "$(remote_path alpha)" "$TEST_ROOT/offline.git"
	run "$SYNC" check demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"not compared with its remote"* && "$output" != *"all in place"* ]]
}
