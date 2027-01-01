#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
}

teardown() {
	teardown_sandbox
}

@test "workspace dry run defaults to CLI output and leaves the checkout untouched" {
	run_in_terminal 110 '' 'timeout 6 "$SYNC" sync demo --dry-run'
	[ "$status" -eq 0 ]
	[[ "$output" != *$'\e[?1049h'* && "$output" == *"dry run finished"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "workspace sync prints its summary without opening an alternate screen" {
	run_in_terminal 110 '' 'timeout 6 "$SYNC" sync --yes demo'
	[ "$status" -eq 0 ]
	[[ "$output" != *$'\e[?1049h'* && "$output" == *"all in place"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ -d "$WORKSPACE/beta/.git" ]
}

@test "workspace sync shows an inline prune prompt and honors decline" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/finished

	run_in_terminal 110 'n\n\033' 'timeout 6 "$SYNC" sync --yes demo'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Delete this branch?"* && "$output" != *$'\e[?1049h'* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/finished
}

@test "sync selection requires a terminal and can be canceled before making changes" {
	run "$SYNC" sync --select
	[ "$status" -eq 2 ]
	[[ "$output" == *"--select requires an interactive terminal"* ]]

	run_in_terminal 110 '\033' 'timeout 6 "$SYNC" sync --select'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Select what to sync"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "plain terminal dry run uses the static report" {
	run_in_terminal 110 '' 'timeout 6 "$SYNC" sync demo --dry-run --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"dry run finished"* ]]
	[[ "$output" != *$'\e[?1049h'* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "non-interactive terminal sync uses static progress and report" {
	run_in_terminal 110 '' 'timeout 6 "$SYNC" sync demo --yes --non-interactive'
	[ "$status" -eq 0 ]
	[[ "$output" == *"all in place"* ]]
	[[ "$output" != *$'\e[?1049h'* && "$output" != *$'\e[?25l'* ]]
}

@test "confirming a single repository in sync selection leaves its siblings untouched" {
	run_in_terminal 110 '\033[C\033[B\033[C\033[C\n\033' 'timeout 8 "$SYNC" sync --select'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Select what to sync"*"Apply sync to demo/alpha"*"Sync results"*"1 changed"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ ! -e "$WORKSPACE/beta" ]
}

@test "canceling sync at the confirmation leaves the workspace untouched" {
	run_in_terminal 110 '\033[C\033[B\033[C\033' 'timeout 6 "$SYNC" sync --select'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync preview"*"Apply sync to demo/alpha"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "app sync shows an absent checkout and previews it without applying" {
	run_in_terminal 110 '/alpha\t\n\033[D\033[D\033\033\033' 'timeout 6 "$SYNC" app sync'
	[ "$status" -eq 0 ]
	[[ "$output" == *"demo"*"Not here"*"/ alpha · 1 matches"*"Not cloned"*"> s  Sync"*"Sync preview"*"demo/alpha · Clone"*"Apply sync to demo/alpha"*"/ alpha · 1 matches"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "app sync applies the selected checkout after reviewing the same preview" {
	run_in_terminal 110 '\033[B\033[B\033[B\n\033[B\t\n\033[C\n\033[D\033[D\033\033' 'timeout 8 "$SYNC" app sync'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync preview"*"demo/alpha · Clone"*"Apply sync to demo/alpha"*"Sync results"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ ! -e "$WORKSPACE/beta" ]
}

@test "app sync requires a new confirmation when archive reception changes the repository list" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/other-computer"
	make_remote gamma main-only
	MANIFEST="$TEST_ROOT/other-computer/workspaces/demo/workspace.toml" register_repo gamma "$(remote_path gamma)"
	git -C "$TEST_ROOT/other-computer" commit -qam 'Register gamma'
	git -C "$TEST_ROOT/other-computer" push -q

	run_in_terminal 120 '\033[B\033[B\033[Bs\033[C\n\033[D\033[D\033\033' 'timeout 9 "$SYNC" app sync'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Apply sync to demo"*"The archive changed. This is the new plan"*"demo/gamma · Clone"*"Apply sync to demo"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "app sync requires a terminal and a workspace named app remains a check target" {
	run "$SYNC" app sync --non-interactive
	[ "$status" -eq 2 ]
	[[ "$output" == *"eng app sync requires an interactive terminal"* ]]
	cp -R "$ENGRAMMA_DIR/workspaces/demo" "$ENGRAMMA_DIR/workspaces/app"
	run "$SYNC" check app --plain
	[[ "$output" == *"workspace/app does not exist"* ]]
	run "$SYNC" app --plain
	[ "$status" -eq 2 ]
	[[ "$output" == *"eng app requires an interactive terminal"* ]]
}

@test "app opens archive review from a workspace and leaving it preserves the archive" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	"$SYNC" note demo alpha "Review without saving"
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"

	run_in_terminal 110 '\033[B\033[B\033[B\n\033[Ba\033[D\033[D\033\033' 'timeout 6 "$SYNC" app sync'
	[ "$status" -eq 0 ]
	[[ "$(terminal_text)" == *"Archive actions"*"Save demo locally"*"repo-notes/alpha.md"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$head" ]
	[ ! -e "$WORKSPACE" ]
}

@test "app archive review saves and sends the workspace without cloning a checkout" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	"$SYNC" note demo alpha "Send this note"

	run_in_terminal 110 'a\033[B\n\033[C\n\033[D\033\033' 'timeout 8 "$SYNC" app sync'
	[ "$status" -eq 0 ]
	[[ "$output" == *"1. Save on this computer · 1 file"*"2. Send to remote · push 1 commit"*"Save demo and send"*"Saved on this computer and sent to remote"* ]]
	[ ! -e "$WORKSPACE" ]
	git -C "$TEST_ROOT/archive.git" show HEAD:workspaces/demo/repo-notes/alpha.md | grep -q "Send this note"
}

@test "app archive review can retry delivery without saving newer notes" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	"$SYNC" note demo alpha "Send this commit"
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm "Save first note"
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	"$SYNC" note demo alpha "Keep this edit local"

	type_in_app true '\033[D\033[B' "$(shown 'Archive files to send')" '\033[C\033[Ba\n\033[C\n\033[D\033\033'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Send 1 saved commit"*"Send to remote · push 1 commit"*"Sent to remote."* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$head" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$head" ]
	grep -q "Keep this edit local" "$NOTES/repo-notes/alpha.md"
	[ ! -e "$WORKSPACE" ]
}

prepare_rejected_push() {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	"$SYNC" note demo alpha "Send after retry"
	printf '#!/bin/sh\nif [ ! -e rejected-once ]; then touch rejected-once; exit 1; fi\n' >"$TEST_ROOT/archive.git/hooks/pre-receive"
	chmod +x "$TEST_ROOT/archive.git/hooks/pre-receive"

}

@test "app retry keeps the sync target visible and returns to the selected workspace" {
	prepare_rejected_push
	run_in_terminal 55 '\033[B\033[B\033[Bs\033[C\np\033[C\n\033[D\033[D\033[D\033\033' 'stty rows 12; timeout 10 "$SYNC" --color never app sync'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync results"*"demo"*"Send the commits of run"*"Archive push confirmed"*"> demo"* ]]
	[[ "$output" != *"warning: could not open directory"* && "$output" != *"save --push-only  "* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" ]
}

@test "sync results can retry a rejected push without repeating the checkout" {
	prepare_rejected_push
	run_in_terminal 120 '\n\033[C\np\033[C\n\033' 'timeout 9 "$SYNC" sync demo --select'
	[ "$status" -eq 1 ]
	[[ "$output" == *"Sync results"*"Send recorded commits"*"Archive push confirmed"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ -d "$WORKSPACE/beta/.git" ]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" ]
}

@test "sync results open the exact run log and its summary" {
	run_in_terminal 120 '\033[B\n\033[C\n/read the log\t\033\033\033' 'timeout 8 "$SYNC" sync demo --select'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync results"*"Read the log of this run"* ]]
	[[ "$output" == *"Sync results"*"Run ID:"*"Scope: demo/alpha"*"Outcome: Completed"* ]]
}

@test "an implicit terminal report falls back without a controlling terminal" {
	run_in_terminal 110 '' 'timeout 6 setsid --wait "$SYNC" sync demo --dry-run'
	[ "$status" -eq 0 ]
	[[ "$output" == *"dry run finished"* && "$output" != *$'\e[?1049h'* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "sync report counts deleted branches separately from checkout changes" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/finished
	run_in_terminal 120 '\n\033[C\n\033[B\033[B\033[B\033[D\033' 'timeout 6 "$SYNC" sync demo --select --prune'
	[ "$status" -eq 0 ]
	[[ "$output" == *"0 changed repos"*"1 local branch deleted"* ]]
	[[ "$output" == *"issue/finished"*"deleted"* ]]
	refute git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/finished
}

@test "Ctrl+C in the completed sync report closes it without changing the saved outcome" {
	export TEST_ROOT
	run env -u CI -u NO_COLOR TERM=xterm-256color bash -c '
		{ printf "\n\033[C\n"; for ((i=0; i<100; i++)); do
			if test -f "$TEST_ROOT/sync-terminal" && grep -q "Read the log" "$TEST_ROOT/sync-terminal"; then
				printf "\003"
				break
			fi
			sleep 0.05
		done; } | timeout 8 script -qefc "\"$SYNC\" sync demo --select" "$TEST_ROOT/sync-terminal"
	'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?1049l'*"all in place"* ]]
	run "$SYNC" log
	[[ "$output" == *"all in place"* && "$output" != *"result 130"* ]]
}

@test "an external SIGINT after sync completes preserves the operation outcome" {
	export TEST_ROOT
	run env -u CI -u NO_COLOR TERM=xterm-256color bash -c '
		{ printf "\n\033[C\n"; for ((i=0; i<100; i++)); do
			if test -f "$TEST_ROOT/sync-terminal" && grep -q "Read the log" "$TEST_ROOT/sync-terminal"; then
				kill -INT "$(cat "$TEST_ROOT/eng.pid")"
				break
			fi
			sleep 0.05
		done; } | timeout 8 script -qefc '"'"'echo $$ >"$TEST_ROOT/eng.pid"; exec env --default-signal=INT "$SYNC" sync demo --select'"'"' "$TEST_ROOT/sync-terminal"
	'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?1049l'*"all in place"* ]]
	run "$SYNC" log
	[[ "$output" == *"all in place"* && "$output" != *"result 130"* ]]
}

@test "archive review refuses a changed push URL even with unchanged HEAD and upstream" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/other.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	local initial
	initial="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	git -C "$ENGRAMMA_DIR" commit -q --allow-empty -m outgoing

	# Change only the push URL just after Git reports the reviewed target.
	export REAL_GIT="$(command -v git)" OTHER="$TEST_ROOT/other.git"
	mkdir "$TEST_ROOT/shim"
	cat >"$TEST_ROOT/shim/git" <<'GIT'
#!/usr/bin/env bash
if [[ "$*" == *"remote get-url --push --all"* ]]; then
	"$REAL_GIT" "$@" || exit 1
	exec "$REAL_GIT" -C "$ENGRAMMA_DIR" remote set-url --push origin "$OTHER"
fi
exec "$REAL_GIT" "$@"
GIT
	chmod +x "$TEST_ROOT/shim/git"
	export PATH="$TEST_ROOT/shim:$PATH"
	run_in_terminal 110 'a\n\033[C\n\033[D\033\033' 'timeout 8 "$SYNC" app sync'
	[[ "$output" == *"push destination changed"* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$initial" ]
	[ "$(git -C "$OTHER" rev-parse HEAD)" = "$initial" ]
}

review_archive() {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	echo "Reviewed text" >>"$NOTES/repo-notes/alpha.md"
	initial="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
}

@test "saving stops when a reviewed file is edited again with the same Git status" {
	review_archive
	export TEST_ROOT NOTES
	# Edit while the confirmation is open, then confirm.
	run env -u CI -u NO_COLOR TERM=xterm-256color bash -c '
		{ printf "\033[D\033[Ba\033[B\n"; for ((i=0; i<200; i++)); do
			if grep -q "Confirm archive action" "$TEST_ROOT/frame" 2>/dev/null; then
				echo "Unseen text" >>"$NOTES/repo-notes/alpha.md"
				printf "\033[C\n\033[D\033\033"
				break
			fi
			sleep 0.05
		done; } | timeout 15 script -qefc "stty rows 34 cols 140; \"$SYNC\" --color never app" "$TEST_ROOT/frame"
	'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Files changed after you opened the review. Nothing was saved or sent."*"Save demo locally"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$initial" ]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$initial" ]
	grep -q "Unseen text" "$NOTES/repo-notes/alpha.md"
}

@test "an edit made while committing is never sent" {
	review_archive
	export REAL_GIT="$(command -v git)" NOTES
	mkdir "$TEST_ROOT/shim"
	cat >"$TEST_ROOT/shim/git" <<'GIT'
#!/usr/bin/env bash
[[ " $* " == *" commit -q "* ]] && echo "Late text" >>"$NOTES/repo-notes/alpha.md"
exec "$REAL_GIT" "$@"
GIT
	chmod +x "$TEST_ROOT/shim/git"
	export PATH="$TEST_ROOT/shim:$PATH"
	run_in_terminal 160 '\033[D\033[Ba\033[B\n\033[C\n\033[D\033\033' 'timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Saved on this computer, not sent"*"A file changed while saving."* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$initial" ]
	git -C "$ENGRAMMA_DIR" show HEAD:workspaces/demo/repo-notes/alpha.md | grep -q "Late text"
}

@test "saving on this computer leaves the remote and the archive objects untouched until confirmed" {
	review_archive
	local objects
	objects="$(find "$ENGRAMMA_DIR/.git/objects" -type f | sort)"
	run_in_terminal 120 '\033[D\033[Ba\033[D\033\033' 'timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[ "$(find "$ENGRAMMA_DIR/.git/objects" -type f | sort)" = "$objects" ]
	[ -n "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]

	run_in_terminal 120 '\033[D\033[Ba\n\033[C\n\033[D\033\033' 'timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Nothing will be sent."*"Saved on this computer. Not sent to"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-list --count '@{upstream}..HEAD')" = 1 ]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$initial" ]
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
}

@test "sync results keep the rejected archive push visible after Back" {
	prepare_rejected_push
	local remote
	remote="$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)"
	run_in_terminal 150 '\033[D\033[B\033[B\033[B\033[Bs\033[C\n\033[D\033\033' 'stty rows 36; timeout 12 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync results"*"Archive push failed"*"Dashboard"*"Archive push failed"* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$remote" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-list --count '@{upstream}..HEAD')" = 1 ]
}
