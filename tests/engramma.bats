#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	git -C "$ENGRAMMA_DIR" init --quiet
	git -C "$ENGRAMMA_DIR" add -A
	git -C "$ENGRAMMA_DIR" commit --quiet -m "notes"
	git clone --quiet --bare "$ENGRAMMA_DIR" "$TEST_ROOT/remotes/engramma.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/remotes/engramma.git"
	git -C "$ENGRAMMA_DIR" fetch --quiet origin
	git -C "$ENGRAMMA_DIR" branch --quiet --set-upstream-to=origin/main
}

teardown() {
	teardown_sandbox
}

# A commit made on the other computer and pushed to the remote.
push_from_other_computer() {
	local other="$TEST_ROOT/other"
	[[ -d "$other" ]] || git clone --quiet "$TEST_ROOT/remotes/engramma.git" "$other"
	echo "$1" >>"$other/workspaces/demo/docs/guide.md"
	git -C "$other" commit --quiet -am "$1"
	git -C "$other" push --quiet
}

@test "downloads the commits of the other computer before syncing" {
	push_from_other_computer "from the other computer"

	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[[ "$output" == *"engramma: fast-forward of 1 commit"*"from"* ]]
	[[ "$output" == *"fast-forward of 1 commit"*"from upstream"* ]]
	grep -q "from the other computer" "$NOTES/docs/guide.md"
}

@test "local check and local plan leave refs unchanged, a complete check fetches without merging" {
	push_from_other_computer "from the other computer"
	local before upstream
	before="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	upstream="$(git -C "$ENGRAMMA_DIR" rev-parse '@{upstream}')"

	for command in "" "check --local" "sync demo --dry-run --local"; do
		# shellcheck disable=SC2086 # each command is a list of words
		run "$SYNC" $command
		[[ "$output" == *"local check"*"not contacted"* || "$output" == *"Sync plan"*"not contacted"* ]]
	done
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse '@{upstream}')" = "$upstream" ]

	run "$SYNC" check
	[[ "$output" == *"complete check"*"sync solves"*"1 commit to receive"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse '@{upstream}')" != "$upstream" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$before" ]
}

@test "shows the commit and its date in the header" {
	local revision
	revision="$(git -C "$ENGRAMMA_DIR" log -1 --format='%h · %cs')"
	run "$SYNC" check
	[[ "$output" == *"$revision"* ]]
}

@test "reports changes of engramma not saved or not sent" {
	echo "new note" >>"$NOTES/docs/guide.md"
	run "$SYNC" setup --yes
	[[ "$output" == *"demo: 1 file to save and send"* ]]
	[[ "$output" == *"eng save demo"* ]]
	[[ "$output" != *"commit to send"* ]]

	git -C "$ENGRAMMA_DIR" commit --quiet -am "note"
	run "$SYNC" setup --yes
	[[ "$output" == *"1 commit to send"*"eng sync"* ]]
	[[ "$output" != *"eng save demo"* ]]
}

@test "does not stop when the remote of engramma cannot be reached" {
	git -C "$ENGRAMMA_DIR" remote set-url origin "$TEST_ROOT/remotes/missing.git"

	run "$SYNC" setup --yes
	[ "$status" -eq 0 ]
	[[ "$output" == *"git fetch failed"* ]]
}

@test "links the engramma command and removes it when detaching" {
	run "$SYNC" setup --yes
	[ "$(readlink "$HOME/.local/bin/engramma")" = "$(realpath "$SYNC")" ]

	[ "$(readlink "$HOME/.local/bin/eng")" = "$(readlink "$HOME/.local/bin/engramma")" ]

	run "$SYNC" detach --yes all
	[ ! -e "$HOME/.local/bin/engramma" ]
	[ ! -L "$HOME/.local/bin/engramma" ]
	[ ! -L "$HOME/.local/bin/eng" ]
}

@test "the session start report is empty when everything is saved" {
	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[ -z "$output" ]

	push_from_other_computer "from the other computer"
	echo "new note" >>"$NOTES/repo-notes/alpha.md"
	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[[ "$output" == *"downloaded 1 commit"*"from the other computer"* ]]
	[[ "$output" == *"1 file"*"with unsaved changes"* ]]
	grep -q "from the other computer" "$NOTES/docs/guide.md"
}

@test "the status line and check count every file of a new folder" {
	mkdir -p "$NOTES/docs/topic"
	echo "a" >"$NOTES/docs/topic/a.md"
	echo "b" >"$NOTES/docs/topic/b.md"
	run "$SYNC" status --short
	[ "$status" -eq 0 ]
	[ "$output" = "engramma ●2" ]

	"$SYNC" sync --yes demo >/dev/null
	mkdir -p "$WORKSPACE/alpha/new"
	echo "a" >"$WORKSPACE/alpha/new/a.txt"
	echo "b" >"$WORKSPACE/alpha/new/b.txt"
	echo "c" >"$WORKSPACE/alpha/new/c.txt"
	run "$SYNC" check
	[[ "$output" == *"alpha"*"3 uncommitted files"* ]]
}

@test "the status line counts archive files to save and commits to push" {
	run "$SYNC" status --short
	[ "$status" -eq 0 ]
	[ -z "$output" ]

	echo "new note" >>"$NOTES/repo-notes/alpha.md"
	echo "draft" >"$ENGRAMMA_DIR/draft.md"
	run "$SYNC" status --short
	[ "$status" -eq 0 ]
	[ "$output" = "engramma ●2" ]

	git -C "$ENGRAMMA_DIR" commit --quiet -am "local note"
	local index="$ENGRAMMA_DIR/.git/index" before
	touch -d '2000-01-01' "$index"
	before="$(stat -c %Y "$index")"
	run "$SYNC" status --short
	[ "$status" -eq 0 ]
	[ "$output" = "engramma ●1 ↑1" ]
	[ "$(stat -c %Y "$index")" = "$before" ]
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain --untracked-files=no)" ]
	[ ! -d "$XDG_STATE_HOME/engramma/logs" ] || [ -z "$(ls -A "$XDG_STATE_HOME/engramma/logs")" ]
}

@test "status always prints a summary of the archive, from local state only" {
	"$SYNC" sync --yes demo >/dev/null
	run "$SYNC" status
	[ "$status" -eq 0 ]
	[[ "$output" == "engramma  Archive  o all saved and sent · 1 workspace · 2 repos on this computer"* ]]

	echo "new note" >>"$NOTES/repo-notes/alpha.md"
	local before
	before="$(snapshot)"
	run "$SYNC" status
	[ "$status" -eq 0 ]
	[[ "$output" == "engramma  Archive  *1 to save · 1 workspace"* ]]
	[[ "$output" == *"save: eng save demo"* ]]
	[ "$(snapshot)" = "$before" ]

	git -C "$ENGRAMMA_DIR" checkout --quiet -- .
	local other="$TEST_ROOT/other-computer"
	git clone --quiet "$(git -C "$ENGRAMMA_DIR" remote get-url origin)" "$other"
	git -C "$other" commit --quiet --allow-empty -m "from the other computer"
	git -C "$other" push --quiet
	git -C "$ENGRAMMA_DIR" fetch --quiet
	run "$SYNC" status
	[[ "$output" == "engramma  Archive  o all saved and sent v1 to receive"*"last fetch just now"* ]]
	[[ "$output" == *"receive: eng sync"* ]]

	run "$SYNC" sync --yes demo --short
	[ "$status" -eq 2 ]
	[[ "$output" == *"--short only works with status"* ]]
}

@test "status does not call an archive without a remote branch sent" {
	git -C "$ENGRAMMA_DIR" branch --quiet --unset-upstream
	run "$SYNC" status
	[ "$status" -eq 0 ]
	[[ "$output" == *"local archive only"* && "$output" == *"No upstream configured for this archive."* ]]
	[[ "$output" != *"all saved and sent"* ]]
}

@test "the status line rejects arguments and reports a missing archive on stderr" {
	run "$SYNC" status --short --verbose
	[ "$status" -eq 2 ]
	run "$SYNC" status demo
	[ "$status" -eq 2 ]
	run "$SYNC" status --json --verbose
	[ "$status" -eq 2 ]

	run bash -c '"$1" --data-dir "$2" status 2>/dev/null' _ "$SYNC" "$TEST_ROOT/missing"
	[ "$status" -eq 1 ]
	[ -z "$output" ]
	run bash -c '"$1" --data-dir "$2" status 2>&1 >/dev/null' _ "$SYNC" "$TEST_ROOT/missing"
	[[ "$output" == *"archive"* || "$output" == *"Archive"* ]]
}

@test "status lists the work not saved or not sent in every workspace, without changing anything" {
	"$SYNC" setup --yes >/dev/null
	"$SYNC" sync --yes demo >/dev/null
	echo "change" >"$WORKSPACE/alpha/new.txt"
	git -C "$WORKSPACE/beta" switch --quiet -c local-only
	git -C "$WORKSPACE/beta" commit --quiet --allow-empty -m "local work"
	local before
	before="$(snapshot)"

	run "$SYNC" check
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha"*"1 uncommitted file"* ]]
	[[ "$output" == *"beta"*"branch local-only is local only, never pushed"* ]]
	[ "$(snapshot)" = "$before" ]
}

@test "status says when everything is saved and sent" {
	"$SYNC" setup --yes >/dev/null
	"$SYNC" sync --yes demo >/dev/null

	run "$SYNC" check
	[ "$status" -eq 0 ]
	[[ "$output" == *"all in place"* ]]
}

@test "links the completion of the names for bash and zsh, and removes it when detaching" {
	local data="$HOME/.local/share"
	local program="$TEST_PROGRAM_ROOT"

	run "$SYNC" setup --yes
	[ "$(readlink "$data/bash-completion/completions/eng")" = "$program/completions/eng.bash" ]
	[ "$(readlink "$data/bash-completion/completions/engramma")" = "$program/completions/eng.bash" ]
	[ "$(readlink "$data/zsh/site-functions/_eng")" = "$program/completions/_eng" ]

	run "$SYNC" detach --yes all
	[ ! -L "$data/bash-completion/completions/eng" ]
	[ ! -L "$data/zsh/site-functions/_eng" ]
}

@test "in zsh check says how to put the completion of eng in fpath" {
	"$SYNC" setup --yes >/dev/null
	rm "$HOME/.zshenv"

	# A commented line or a mention outside fpath does not count.
	printf '# fpath=(~/.local/share/zsh/site-functions $fpath)\nexport NOTE=zsh/site-functions\n' >"$HOME/.zshenv"

	SHELL=/bin/zsh run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"completion of eng not in fpath"* ]]
	[[ "$output" == *'fpath=("${XDG_DATA_HOME:-$HOME/.local/share}/zsh/site-functions" $fpath)'"' >> ~/.zshenv"* ]]

	echo 'fpath=(~/.local/share/zsh/site-functions $fpath)' >>"$HOME/.zshrc"
	SHELL=/bin/zsh run "$SYNC" check
	[ "$status" -eq 0 ]
	[[ "$output" != *"not in fpath"* ]]

	SHELL=/bin/bash run "$SYNC" check
	[[ "$output" != *"fpath"* ]]
}

# A shared file linked on this computer, in the archive and on the remote.
link_global_profile() {
	mkdir -p "$ENGRAMMA_DIR/shared/shell"
	printf 'export FROM_ENGRAMMA=1\n' >"$ENGRAMMA_DIR/shared/shell/profile"
	archive_links 'shell/profile ${HOME}/.profile-test'
	git -C "$ENGRAMMA_DIR" add -A
	git -C "$ENGRAMMA_DIR" commit --quiet -m "shared profile"
	git -C "$ENGRAMMA_DIR" push --quiet
	"$SYNC" setup --yes >/dev/null || true
	[ "$(readlink "$HOME/.profile-test")" = "$ENGRAMMA_DIR/shared/shell/profile" ]
}

# The other computer stops sharing the file: entry and file removed.
remove_global_profile_on_other_computer() {
	local other="$TEST_ROOT/other"
	[[ -d "$other" ]] || git clone --quiet "$TEST_ROOT/remotes/engramma.git" "$other"
	git -C "$other" pull --quiet
	git -C "$other" rm --quiet shared/shell/profile
	MANIFEST="$other/engramma.toml" archive_links
	git -C "$other" commit --quiet -am "profile no longer shared"
	git -C "$other" push --quiet
}

@test "the session start keeps a file removed from engramma as an independent copy" {
	link_global_profile
	remove_global_profile_on_other_computer

	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[ "$status" -eq 0 ]
	[[ "$output" == *"shell/profile was removed from engramma; ~/.profile-test is now an independent copy of its last version."* ]]
	[ ! -L "$HOME/.profile-test" ]
	[ "$(cat "$HOME/.profile-test")" = "export FROM_ENGRAMMA=1" ]
	[ "$(stat -c %a "$HOME/.profile-test")" = 644 ]

	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[[ "$output" != *"profile"* ]]
}

@test "after a plain git pull check reports the broken link and setup keeps the last version" {
	link_global_profile
	remove_global_profile_on_other_computer
	git -C "$ENGRAMMA_DIR" pull --quiet

	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"shell/profile: removed from engramma, ~/.profile-test points to nothing"* ]]
	[ "$(solution "shell/profile: removed from engramma")" = "sync eng sync shared" ]
	[ -L "$HOME/.profile-test" ]

	run "$SYNC" setup --dry-run
	[[ "$output" == *"~/.profile-test would become an independent copy of its last version"* ]]
	[ -L "$HOME/.profile-test" ]

	run "$SYNC" setup --yes
	[[ "$output" == *"shell/profile: removed from engramma, ~/.profile-test is now an independent copy of its last version"* ]]
	[ "$(cat "$HOME/.profile-test")" = "export FROM_ENGRAMMA=1" ]
}

@test "sync keeps a file removed from engramma while downloading the update" {
	link_global_profile
	remove_global_profile_on_other_computer

	run "$SYNC" sync --yes demo
	[[ "$output" == *"~/.profile-test is now an independent copy of its last version"* ]]
	[ "$(cat "$HOME/.profile-test")" = "export FROM_ENGRAMMA=1" ]
}

@test "a workspace sync keeps a file removed from engramma even with nothing to download" {
	link_global_profile
	remove_global_profile_on_other_computer
	git -C "$ENGRAMMA_DIR" pull --quiet

	run "$SYNC" sync demo --dry-run
	[[ "$output" == *"~/.profile-test would become an independent copy of its last version"* ]]
	[ -L "$HOME/.profile-test" ]

	run "$SYNC" sync --yes demo
	[[ "$output" == *"~/.profile-test is now an independent copy of its last version"* ]]
	[ "$(cat "$HOME/.profile-test")" = "export FROM_ENGRAMMA=1" ]
}

@test "a shared file deleted but not committed is reported, never restored" {
	link_global_profile
	rm "$ENGRAMMA_DIR/shared/shell/profile"

	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"shell/profile: deleted in engramma but not committed, ~/.profile-test points to nothing"* ]]
	[ "$(solution "deleted in engramma but not committed")" = "None None" ]

	ENGRAMMA_SESSION_START=update run "$SYNC" session-start
	[[ "$output" == *"shell/profile is deleted in engramma but not committed"* ]]
	[ -L "$HOME/.profile-test" ]
}

@test "the commands pointing to a copy of the program that no longer exists move to this one" {
	local program="$TEST_PROGRAM_ROOT"
	"$SYNC" setup --yes >/dev/null
	ln -sfn "$TEST_ROOT/deleted-clone/bin/eng" "$HOME/.local/bin/eng"
	ln -sfn "$TEST_ROOT/deleted-clone/completions/_eng" "$HOME/.local/share/zsh/site-functions/_eng"

	run "$SYNC" check
	[ "$status" -eq 1 ]
	[[ "$output" == *"points to $TEST_ROOT/deleted-clone/bin/eng, which no longer exists"* ]]
	[ "$(solution "deleted-clone/bin/eng, which no longer exists")" = "sync eng sync shared" ]
	[ "$(solution "deleted-clone/completions/_eng, which no longer exists")" = "sync eng sync shared" ]

	run "$SYNC" setup --yes
	[[ "$output" == *"no longer exists, now points to $SYNC"* ]]
	[ "$(readlink "$HOME/.local/bin/eng")" = "$SYNC" ]
	[ "$(readlink "$HOME/.local/share/zsh/site-functions/_eng")" = "$program/completions/_eng" ]

	# A copy that still exists is never taken over.
	mkdir -p "$TEST_ROOT/other/bin"
	touch "$TEST_ROOT/other/bin/eng"
	ln -sfn "$TEST_ROOT/other/bin/eng" "$HOME/.local/bin/eng"
	run "$SYNC" setup --yes
	[ "$(readlink "$HOME/.local/bin/eng")" = "$TEST_ROOT/other/bin/eng" ]
	[[ "$output" == *"point to another copy of the program"* ]]
}

# What bash would propose after the given words of the command line.
complete_eng() {
	mkdir -p "$TEST_ROOT/bin"
	ln -sf "$SYNC" "$TEST_ROOT/bin/eng"
	PATH="$TEST_ROOT/bin:$PATH" bash -c '
		source "$1"
		shift
		COMP_WORDS=("$@")
		COMP_CWORD=$((${#COMP_WORDS[@]} - 1))
		_eng
		printf "%s\n" "${COMPREPLY[@]}"' _ "$BATS_TEST_DIRNAME/../completions/eng.bash" eng "$@"
}

complete_eng_zsh() {
	mkdir -p "$TEST_ROOT/bin"
	ln -sf "$SYNC" "$TEST_ROOT/bin/eng"
	PATH="$TEST_ROOT/bin:$PATH" zsh -f -c '
		script=$1
		shift
		service=eng
		words=(eng "$@")
		CURRENT=${#words}
		compadd() {
			[[ $1 != -- ]] || shift
			printf "%s\n" "$@"
		}
		source "$script"
	' _ "$BATS_TEST_DIRNAME/../completions/_eng" "$@"
}

@test "bash and zsh complete the Rust configuration keys and choices" {
	[ "$(complete_eng config un)" = "unset" ]
	[ "$(complete_eng config set th | sort | tr '\n' ' ')" = "theme threads " ]
	[ "$(complete_eng config set icons n)" = "nerd" ]
	[ "$(complete_eng config get logs)" = "logs_keep" ]
	[ "$(complete_eng config --a)" = "--all" ]
	[ "$(complete_eng check demo --br)" = "--browse" ]

	local keys
	keys="$("$SYNC" config | awk 'NR > 1 && NF {print $1}' | sort)"
	[ "$(complete_eng config set "" | sort)" = "$keys" ]
	[ "$(complete_eng_zsh config set "" | sort)" = "$keys" ]

	local key values value
	for key in parallel courier icons theme color density progress prune session_start; do
		values="$(complete_eng config set "$key" "" | paste -sd ' ' -)"
		[ -n "$values" ]
		[ "$(complete_eng_zsh config set "$key" "" | paste -sd ' ' -)" = "$values" ]
		for value in $values; do
			run "$SYNC" config set "$key" "$value"
			[ "$status" -eq 0 ]
		done
	done
	[ "$(complete_eng config set theme l)" = "light" ]
}

@test "bash completes commands, workspaces of engramma and options" {
	[[ "$(complete_eng "")" == *"sync"*"setup"*"detach"* ]]
	[[ "$(complete_eng "")" == *"demo"* ]]
	[ "$(complete_eng --data-dir "$ENGRAMMA_DIR" save "")" = $'shared\ndemo' ]
	[[ "$(complete_eng detach "")" == *"all"*"shared"* ]]
	[ "$(complete_eng --data-dir "$ENGRAMMA_DIR" sync "")" = $'shared\ndemo\ntools' ]
	[[ "$(complete_eng "")" == *"check"* ]]
	[ "$(complete_eng app lo)" = log ]
	[ "$(complete_eng_zsh app lo | grep -x log)" = log ]
	[ "$(complete_eng sync --pr)" = "--prune" ]
	[ "$(complete_eng status --sh)" = "--short" ]
	[ "$(complete_eng sync demo --re)" = "--repo" ]
	[ "$(complete_eng sync demo --repo a)" = "alpha" ]
	[ "$(complete_eng setup --pr)" = "" ]
	[ "$(complete_eng sync to)" = tools ]
	[ "$(complete_eng check to)" = tools ]
	[ "$(complete_eng save to)" = "" ]
	[ "$(complete_eng --vers)" = "--version" ]
	[ "$(complete_eng sync -j "")" = "" ]
}

@test "save commits and pushes only the files of one workspace" {
	echo "note" >"$NOTES/docs/new.md"
	mkdir -p "$ENGRAMMA_DIR/shared"
	echo "other" >"$ENGRAMMA_DIR/shared/other.txt"

	run "$SYNC" save demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 file"*"in one commit"*"docs(demo): update notes and memory"* ]]
	[[ "$output" == *"pushed"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" log -1 --format=%s origin/main)" = "docs(demo): update notes and memory" ]
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain -- workspaces/demo)" ]
	[ -n "$(git -C "$ENGRAMMA_DIR" status --porcelain -- shared)" ]

	run "$SYNC" save demo
	[[ "$output" == *"nothing to save"* ]]
}

@test "save counts every file of a new folder, not the folder as one change" {
	mkdir -p "$NOTES/docs/topic"
	echo "a" >"$NOTES/docs/topic/a.md"
	echo "b" >"$NOTES/docs/topic/b.md"
	echo "c" >"$NOTES/docs/topic/c.md"

	run "$SYNC" save demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"3 files"*"in one commit"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" show --name-only --format= HEAD | wc -l)" -eq 3 ]
}

@test "new and add refuse options instead of storing them as data" {
	run "$SYNC" new trial -n
	[ "$status" -eq 2 ]
	[ ! -e "$ENGRAMMA_DIR/workspaces/trial" ]
	run "$SYNC" add demo git@example.com:team/x.git -n
	[ "$status" -eq 2 ]
	refute grep -q -- "-n" "$NOTES/workspace.toml"
}

@test "save shared works without a skills folder" {
	mkdir -p "$ENGRAMMA_DIR/shared"
	echo "new" >"$ENGRAMMA_DIR/shared/file.txt"
	[ ! -e "$ENGRAMMA_DIR/skills" ]
	run "$SYNC" save shared
	[ "$status" -eq 0 ]
	[ "$(git -C "$ENGRAMMA_DIR" log -1 --format=%s)" = "chore(shared): update shared configuration" ]
}

@test "save retries a failed push when there are no new files" {
	echo "note" >"$NOTES/docs/new.md"
	git -C "$ENGRAMMA_DIR" remote set-url origin "$TEST_ROOT/remotes/missing.git"
	run "$SYNC" save demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"push failed"* ]]
	local saved
	saved="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	git -C "$ENGRAMMA_DIR" remote set-url origin "$TEST_ROOT/remotes/engramma.git"
	run "$SYNC" save demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 commit already saved, to push"*"pushed"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$saved" ]
	[ "$(git -C "$TEST_ROOT/remotes/engramma.git" rev-parse main)" = "$saved" ]
}

@test "native memory saved on one computer reaches the other through sync" {
	local other="$TEST_ROOT/other" memory
	git clone --quiet "$TEST_ROOT/remotes/engramma.git" "$other"
	"$SYNC" sync --yes demo >/dev/null
	memory="$(memory_dir_for "$WORKSPACE/alpha")"
	echo "memory from the first computer" >"$memory/MEMORY.md"
	"$SYNC" sync --yes demo >/dev/null
	git -C "$other" pull --quiet --ff-only
	[ "$(cat "$other/workspaces/demo/memory/alpha/MEMORY.md")" = "memory from the first computer" ]
	echo "memory from the second computer" >"$other/workspaces/demo/memory/alpha/MEMORY.md"
	git -C "$other" commit --quiet -am "second computer"
	git -C "$other" push --quiet
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(cat "$memory/MEMORY.md")" = "memory from the second computer" ]
}

@test "conflicting local memory survives an update from another computer" {
	"$SYNC" sync --yes demo >/dev/null
	local memory other="$TEST_ROOT/other"
	memory="$(memory_dir_for "$WORKSPACE/alpha")"
	git clone --quiet "$TEST_ROOT/remotes/engramma.git" "$other"
	echo "local memory" >"$memory/MEMORY.md"
	echo "remote memory" >"$other/workspaces/demo/memory/alpha/MEMORY.md"
	git -C "$other" commit --quiet -am "second computer"
	git -C "$other" push --quiet
	run "$SYNC" sync --yes demo
	[[ "$output" == *"not applied"* ]]
	[ "$(cat "$memory/MEMORY.md")" = "local memory" ]
	[ "$(git -C "$ENGRAMMA_DIR" show origin/main:workspaces/demo/memory/alpha/MEMORY.md)" = "remote memory" ]
}

@test "new creates an empty workspace and add puts a repo in it" {
	run "$SYNC" new trial clients/trial
	[ "$status" -eq 0 ]
	local file="$ENGRAMMA_DIR/workspaces/trial/workspace.toml"
	grep -qx 'location = "clients/trial"' "$file"
	[ -f "$ENGRAMMA_DIR/workspaces/trial/README.md" ]

	run "$SYNC" add trial git@example.com:team/trial-api.git main
	[ "$status" -eq 0 ]
	grep -qx 'trial-api = { url = "git@example.com:team/trial-api.git", branch = "main" }' "$file"

	run "$SYNC" add trial https://example.com/team/trial-api.git
	[ "$status" -eq 1 ]

	printf 'trial-web = "git@example.com:team/trial-web.git"  # mine\n\n[requires]\nphp = "legacy site"' >>"$file"
	run "$SYNC" add trial git@example.com:team/trial-docs.git
	[ "$status" -eq 0 ]
	[ "$(tail -n 5 "$file")" = 'trial-web = "git@example.com:team/trial-web.git"  # mine
trial-docs = "git@example.com:team/trial-docs.git"

[requires]
php = "legacy site"' ]
	run "$SYNC" new trial
	[ "$status" -eq 1 ]
}

@test "new refuses the names of commands and of the shared part" {
	local name
	for name in sync check shared all help app; do
		run "$SYNC" new "$name"
		[ "$status" -eq 2 ]
		[[ "$output" == *"reserved"* ]]
		[ ! -e "$ENGRAMMA_DIR/workspaces/$name" ]
	done
}

@test "help explains the dashboard and direct commands in plain words" {
	run "$SYNC" --help
	[ "$status" -eq 0 ]
	[[ "$output" == *"Run eng for a quick local check. Run eng app to open the dashboard or current workspace."*"check"*"checks"* ]]
	[[ "$output" == *"Daily commands"*"Inspect and review"*"Workspaces and archive"*"Configuration and maintenance"* ]]
	[[ "$output" == *"shared"* ]]
	[[ "$output" != *"drift"* && "$output" != *"projected"* ]]
	run "$SYNC" app --help
	[[ "$output" == *"Usage: eng app"*"Example: eng app sync"* ]]
	run "$SYNC" check --help
	[[ "$output" == *"--browse"* ]]
	[[ "$output" == *"Fetching updates Git references"* ]]
	run "$SYNC" help sync
	[[ "$output" == *"--dry-run"*"--local"*"--yes to apply"* ]]
	run "$SYNC" config --help
	[[ "$output" == *"--all"* ]]

	run "$SYNC" --session-start
	[ "$status" -eq 2 ]
}

@test "log prints the log of the last run outside a terminal" {
	"$SYNC" check demo >/dev/null || true
	run "$SYNC" log
	[ "$status" -eq 0 ]
	[[ "$output" == *"check"* ]]
}

@test "sync retries offline workspace changes without committing other workspaces" {
	mkdir -p "$ENGRAMMA_DIR/workspaces/other"
	echo private >"$ENGRAMMA_DIR/workspaces/other/note.md"
	echo local >"$NOTES/docs/new.md"
	git -C "$ENGRAMMA_DIR" remote set-url origin "$TEST_ROOT/missing.git"
	run "$SYNC" sync --yes demo
	[ "$status" -ne 0 ]
	local saved
	saved="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	[ "$(git -C "$ENGRAMMA_DIR" show HEAD:workspaces/demo/docs/new.md)" = local ]
	refute git -C "$ENGRAMMA_DIR" cat-file -e HEAD:workspaces/other/note.md
	git -C "$ENGRAMMA_DIR" remote set-url origin "$TEST_ROOT/remotes/engramma.git"
	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(git -C "$TEST_ROOT/remotes/engramma.git" rev-parse main)" = "$saved" ]
}

@test "single repo sync leaves tracked archive deletions for a wider sync" {
	run "$SYNC" sync --yes demo --repo alpha --plain
	[ "$status" -eq 0 ]
	[[ "$output" != *"could not open directory"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]

	mv "$NOTES/repo-notes" "$TEST_ROOT/removed-notes"
	run "$SYNC" sync --yes demo --repo alpha --plain
	[ "$status" -eq 0 ]
	run git -C "$TEST_ROOT/remotes/engramma.git" ls-tree HEAD -- workspaces/demo/repo-notes/alpha.md
	[ "$status" -eq 0 ]
	[ -n "$output" ]
	[ ! -e "$NOTES/repo-notes/alpha.md" ]
}

@test "single repo sync updates one checkout and leaves archive changes uncommitted" {
	"$SYNC" sync --yes demo >/dev/null
	local beta_before="$(git -C "$WORKSPACE/beta" show-ref)"
	git -C "$WORKSPACE/beta" remote set-url origin "$(remote_path alpha)"
	push_to_remote alpha develop "advance alpha"
	push_to_remote beta main "advance beta"
	printf 'Selected note\n' >"$NOTES/repo-notes/alpha.md"
	printf 'Sibling note\n' >"$NOTES/repo-notes/beta.md"
	git -C "$ENGRAMMA_DIR" add -- workspaces/demo/repo-notes/beta.md
	mkdir -p "$NOTES/memory/beta"
	printf 'Selected memory\n' >"$NOTES/memory/alpha/MEMORY.md"
	printf 'Sibling memory\n' >"$NOTES/memory/beta/MEMORY.md"
	printf 'Shared documentation\n' >>"$NOTES/docs/guide.md"

	run "$SYNC" sync --yes demo --repo alpha
	[ "$status" -eq 0 ]
	[ "$(git -C "$WORKSPACE/alpha" rev-parse HEAD)" = "$(git -C "$(remote_path alpha)" rev-parse refs/heads/develop)" ]
	[ "$(git -C "$WORKSPACE/beta" show-ref)" = "$beta_before" ]
	[ ! -e "$(memory_dir_for "$WORKSPACE/beta")" ]
	local archive="$TEST_ROOT/remotes/engramma.git"
	[ "$(cat "$NOTES/repo-notes/alpha.md")" = 'Selected note' ]
	[ "$(cat "$NOTES/memory/alpha/MEMORY.md")" = 'Selected memory' ]
	[ "$(git -C "$archive" show HEAD:workspaces/demo/repo-notes/alpha.md)" != 'Selected note' ]
	[ "$(git -C "$archive" rev-parse HEAD)" = "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" ]
	refute git -C "$archive" cat-file -e HEAD:workspaces/demo/repo-notes/beta.md
	refute git -C "$archive" cat-file -e HEAD:workspaces/demo/memory/beta/MEMORY.md
	[ "$(git -C "$archive" show HEAD:workspaces/demo/docs/guide.md)" = guide ]
	[ "$(git -C "$ENGRAMMA_DIR" diff --cached --name-only)" = workspaces/demo/repo-notes/beta.md ]
}

@test "the summary does not list archive work that the sync saved and pushed" {
	"$SYNC" sync --yes demo >/dev/null
	echo "earlier note" >>"$NOTES/docs/guide.md"
	git -C "$ENGRAMMA_DIR" commit --quiet -am "earlier note"
	echo "new note" >>"$NOTES/docs/guide.md"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[[ "$output" == *"Saved on this computer: "* ]]
	[[ "$output" == *"2 archive commits pushed"* ]]
	[[ "$output" != *"commit to send"* ]]
	[[ "$output" != *"to save and send"* ]]
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-list --count '@{upstream}..HEAD')" -eq 0 ]
}

@test "the summary keeps the archive commits a failed push left on this computer" {
	"$SYNC" sync --yes demo >/dev/null
	echo "new note" >>"$NOTES/docs/guide.md"
	printf '#!/bin/sh\nexit 1\n' >"$TEST_ROOT/remotes/engramma.git/hooks/pre-receive"
	chmod +x "$TEST_ROOT/remotes/engramma.git/hooks/pre-receive"

	run "$SYNC" sync --yes demo
	[ "$status" -eq 1 ]
	[[ "$output" == *"push failed"* ]]
	[[ "$output" == *"archive"*"1 commit to send"* ]]
}

@test "archive save messages belong to the archive, not to the last workspace" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$ENGRAMMA_DIR" branch --unset-upstream

	run "$SYNC" sync --yes demo
	[ "$status" -eq 0 ]
	[ "$(grep -c "No remote configured: the archive stays on this computer" <<<"$output")" -eq 1 ]
	[[ ! "$output" =~ demo[[:space:]]+No\ remote ]]
}

@test "status separates local project edits from an archive without an upstream" {
	"$SYNC" sync --yes demo >/dev/null
	echo edit >"$WORKSPACE/alpha/local-file"
	git -C "$ENGRAMMA_DIR" branch --unset-upstream
	run "$SYNC" status -v
	[ "$status" -eq 0 ]
	[[ "$output" == *"no tracked remote branch"*"Project code"*"demo/alpha  1 uncommitted file"* ]]
	[[ "$output" != *"all saved and sent"* ]]
}

@test "terminal handoff shows the archive and both local checkouts against cached references" {
	"$SYNC" sync --yes demo >/dev/null
	echo edit >"$WORKSPACE/alpha/local-file"
	run_in_terminal 100 '' 'NO_COLOR=1 "$SYNC" status'
	[ "$status" -eq 0 ]
	[[ "$output" == *"all saved and sent"* ]]
	[[ "$output" != *"demo/alpha"* && "$output" != *"THIS COMPUTER"* ]]
	run_in_terminal 100 '' 'NO_COLOR=1 "$SYNC" status --verbose'
	[ "$status" -eq 0 ]
	[[ "$output" == *"THIS COMPUTER"*"REMOTE"*"Notes and rules"*"demo/alpha"*"Local work"*"demo/beta"*"Aligned"* ]]
}

@test "browsing requires a terminal and a filtered project opens its details" {
	run "$SYNC" status --browse
	[ "$status" -eq 2 ]
	[[ "$output" == *"needs an interactive terminal"* ]]
	"$SYNC" sync --yes demo >/dev/null
	run_in_terminal 100 'alpha\nq\n' 'timeout 10 "$SYNC" status --browse'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Local branches and their upstreams"*"Commits absent from known remote branches"* ]]
}

@test "courier shows confirmation only for a confirmed archive push" {
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	printf 'courier = true\n' >"$XDG_CONFIG_HOME/engramma/config.toml"
	echo outgoing >>"$NOTES/repo-notes/alpha.md"
	run_in_terminal 100 '' '"$SYNC" save demo'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Archive branch confirmed by remote."* ]]
	git -C "$ENGRAMMA_DIR" remote set-url --push origin "$TEST_ROOT/missing.git"
	echo pending >>"$NOTES/repo-notes/alpha.md"
	run_in_terminal 100 '' '"$SYNC" save demo'
	[ "$status" -eq 1 ]
	[[ "$output" == *"Delivery unconfirmed."* && "$output" != *"Archive branch confirmed by remote."* ]]
}
