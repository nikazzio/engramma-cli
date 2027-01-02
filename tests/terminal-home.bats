#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
}

teardown() {
	teardown_sandbox
}

@test "eng app opens the dashboard and Escape restores the terminal" {
	run_in_terminal 110 '\033[D\033[B\033[F\033\033' 'stty rows 24; timeout 6 "$SYNC" app'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?1049h'*"Dashboard"*"Archive"*"No remote"*"All workspaces + shared"*"Shared files"*"demo"*"Not here"*"Logs"*"Settings"*"Help"*$'\e[?1049l'* ]]
	[[ "$output" != *"Inspect workspace status"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "short app menu reports the displayed range before and after scrolling" {
	run_in_terminal 55 '\033[D\033[B\033[F\033\033' 'stty rows 11; timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"of 10"*"> Archive"*"-10 of 10"*"> Help"* ]]
}

@test "bare eng and direct commands stay in the shell on a color terminal" {
	for command in "" "check" "sync demo --dry-run" "sync --yes demo --repo alpha" "sync --yes"; do
		export command
		run_in_terminal 110 '' 'timeout 8 "$SYNC" $command'
		[[ "$output" != *$'\e[?1049h'* ]]
		[[ "$output" == *$'\e['*m* ]]
		[[ "$status" -le 1 ]]
	done
	[ -d "$WORKSPACE/alpha/.git" ]
}

@test "app navigation keeps one terminal and a themed header through confirmation and back" {
	for theme in light mocha; do
		export theme
		run_in_terminal 110 '\033[D\033[B\033[B\033[B\033[B\n\033[Bs\033[C\t\033[D\033[D\033\033' 'ENGRAMMA_THEME="$theme" timeout 8 "$SYNC" app'
		[ "$status" -eq 0 ]
		local start=$'\e[?1049h' end=$'\e[?1049l'
		[[ "${output#*"$start"}" != *"$start"* && "${output%*"$end"}" != *"$end"* ]]
		[[ "$(terminal_text)" == *"engramma › Dashboard"*"Dashboard › demo"*"Dashboard › demo › alpha"*"demo / alpha"*"demo › alpha › Sync preview"*"demo/alpha · Clone"*"Apply sync to demo/alpha"* ]]
		local accent=$'\e[7m\e[1m\e[38;2;52;65;158m'
		if [[ "$theme" == mocha ]]; then
			[[ "$output" == *$'\e[38;2;255;60;200me'* ]]
			accent=$'\e[7m\e[1m\e[38;2;180;190;254m'
		fi
		[[ "$output" == *"${accent}> Archive"*"$accent"*"> demo"*"$accent"*"> alpha"*"${accent}>[ Cancel"*"${accent}>[ Apply sync"* ]]
		[ ! -e "$WORKSPACE" ]
	done
}

@test "bare eng retains check output for plain and redirected runs" {
	run "$SYNC" check
	local check_status="$status"
	[[ "$output" == *"not yet on this computer"* ]]
	run "$SYNC"
	[ "$status" -eq "$check_status" ]
	[[ "$output" == *"not yet on this computer"* ]]
	run_in_terminal 90 '' 'timeout 6 "$SYNC" --plain'
	[ "$status" -eq "$check_status" ]
	[[ "$output" != *$'\e[?1049h'* ]]
}

@test "workspace chooser opens repository scope and checks just that checkout" {
	"$SYNC" sync --yes demo >/dev/null
	run_in_terminal 110 '\033[C\033[B\033[C\033' 'timeout 6 "$SYNC" check --select'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Choose what to check"*"Entire workspace · demo"*"Repository · alpha"*"Check diagnostics"*"Complete check · demo/alpha"* ]]
}

@test "app check reaches a scoped report in a short narrow colorless terminal" {
	"$SYNC" sync --yes demo >/dev/null
	run_in_terminal 55 '\033[B\033[B\033[B\n\033[Bc\033[D\033[D\033\033' 'stty rows 12; timeout 6 "$SYNC" --color never app check'
	[ "$status" -eq 0 ]
	[[ "$output" == *"demo › alpha › Check results"*"Complete check · demo/alpha"* ]]
	[[ "$output" != *$'\e[38;'* ]]
	[[ "$output" == *$'\e[?1049l'* ]]
}

@test "an action launched from home returns to the dashboard" {
	mkdir -p "$XDG_STATE_HOME/engramma/logs"
	echo "Latest run details" >"$XDG_STATE_HOME/engramma/logs/2026-04-19-123456.log"
	run_in_terminal 110 '\033[D\033[B/Logs\n\033[D\033\033\033' 'timeout 6 "$SYNC" app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Dashboard"*"Logs"*"Latest run details"*"Dashboard"*$'\e[?1049l'* ]]
}

@test "app settings lists the values beside each setting and applies the chosen one" {
	run_in_terminal 110 '\t\033[B\033[B\n\033[D\033' 'timeout 6 "$SYNC" app settings'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Appearance & output"*"mocha"*"light"*"theme = light"* ]]
	run "$SYNC" config get theme
	[ "$output" = light ]
	run_in_terminal 110 '\t\033[B\033[B\n\033[D\033' 'timeout 6 "$SYNC" app settings'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Remove from this computer (default auto)"*"theme = auto"* ]]
	mkdir -p "$ENGRAMMA_CLAUDE_HOME"
	run_in_terminal 110 '/session\t\033[B\n\033[D\033\033' 'timeout 6 "$SYNC" app settings'
	[ "$status" -eq 0 ]
	run "$SYNC" config get session_start
	[ "$output" = check ]
	grep -q "session-start" "$ENGRAMMA_CLAUDE_HOME/settings.json"
}

@test "offline help filters topics and opens from the dashboard" {
	run_in_terminal 110 '/eng sync\t\033\033\033' 'timeout 6 "$SYNC" app help'
	[ "$status" -eq 0 ]
	[[ "$(terminal_text)" == *"Offline command reference"*"eng sync"*"Example: eng sync demo --dry-run --browse"* ]]
	run_in_terminal 110 '?\033[D\033\033' 'timeout 6 "$SYNC" app sync'
	[ "$status" -eq 0 ]
	[[ "$(terminal_text)" == *"Dashboard"*"Offline command reference"*"Dashboard"* ]]
}

# A text is left with Esc: the character after it keeps Esc apart from the next key.
@test "app search reads the same notes as the direct command" {
	run_in_terminal 110 '\n\nalpha note\n\033[D\033.\033[D\033[D\033\033' 'timeout 6 "$SYNC" app search'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Search results"*"workspaces/demo/repo-notes/alpha.md:1"*"alpha note"* ]]
	run "$SYNC" search "alpha note" --workspace demo --scope notes
	[ "$status" -eq 0 ]
	[[ "$output" == *"workspaces/demo/repo-notes/alpha.md:1"*"alpha note"* ]]
}

@test "app adds a literal note in the selected repo with local confirmation" {
	run_in_terminal 110 '\033[C\033[B\033[CRelease check?\n\033[C\n\033\033[D\033[D\033' 'timeout 6 "$SYNC" app note'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Confirm note"*"Save note locally"*"Note saved"*"eng save demo"* ]]
	run "$SYNC" search "Release check?" --workspace demo --scope notes
	[ "$status" -eq 0 ]
	[[ "$output" == *"workspaces/demo/repo-notes/alpha.md"*"Release check?"* ]]
}

@test "a canceled note confirmation restores the draft and Escape returns to its target" {
	run_in_terminal 55 '\n\033[B\nNot saved\n\033[D\033.\033[D\033' 'stty rows 12; timeout 6 "$SYNC" --color never app note'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Confirm note"*"Add note"*"> Not saved"*"Repository · alpha"* ]]
	refute grep -q 'Not saved' "$ENGRAMMA_DIR/workspaces/demo/repo-notes/alpha.md"
}

@test "leaving the values of a setting without Enter changes nothing" {
	run_in_terminal 110 '\t\033[B\033[B\033[D\033' 'timeout 6 "$SYNC" app settings'
	[ "$status" -eq 0 ]
	run "$SYNC" config get theme
	[ "$output" = auto ]
}

@test "app branch cleanup requires explicit selection and confirmation" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/finished
	run_in_terminal 110 '\033[B\033[B\033[B\n\033[Bs\033[C\n\n\033[D\033[D\033[D\033[D\033[D\033\033' 'timeout 9 "$SYNC" app sync'
	[ "$status" -eq 0 ]
	[[ "$(terminal_text)" == *"Finished branches"*"demo/alpha"*"issue/finished"*"Confirm branch cleanup"*"issue/finished"*"Delete local branches"*"Finished branches"*"Sync results"* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/finished
}

@test "app opens the registered checkout from a subdirectory and returns to its dashboard row" {
	"$SYNC" sync --yes demo >/dev/null
	mkdir -p "$WORKSPACE/beta/src"
	cd "$WORKSPACE/beta/src"
	run_in_terminal 110 'c\033[D\033[D\033\033' 'timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"› Dashboard › demo"*"> beta"*"Check diagnostics"*"demo/beta"*"> beta"*"> demo"* ]]
	[[ "$output" != *"Choose a workspace"* ]]
	run_in_terminal 80 '\033' 'timeout 6 "$SYNC" app help'
	[[ "$output" != *"Dashboard"* ]]
}

@test "dashboard does not infer a workspace from an unrelated checkout or changed origin" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" remote set-url origin "$(remote_path beta)"
	git init -q "$WORKSPACE/alpha/other"
	for dir in "$WORKSPACE/alpha" "$WORKSPACE/alpha/other"; do
		cd "$dir"
		run_in_terminal 80 '\033[D\033\033' 'timeout 6 "$SYNC" app'
		[ "$status" -eq 0 ]
		[[ "$output" == *"> Overview"* ]]
		[[ "$output" != *"Dashboard › demo"* ]]
	done
}

@test "managed checkout detection respects local overrides and rejects two owners" {
	"$SYNC" sync --yes demo >/dev/null
	mv "$WORKSPACE" "$HOME/moved"
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	echo "demo $HOME/moved" >"$XDG_CONFIG_HOME/engramma/paths"
	cd "$HOME/moved/alpha"
	run_in_terminal 55 '\033[D\033\033' 'stty rows 12; timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Dashboard › demo"*"> alpha"*"> demo"* ]]
	cp -R "$NOTES" "$ENGRAMMA_DIR/workspaces/second"
	echo "second $HOME/moved" >>"$XDG_CONFIG_HOME/engramma/paths"
	run_in_terminal 80 '\033[D\033\033' 'timeout 6 "$SYNC" app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"> Overview"* ]]
}

@test "dashboard shortcuts preview the selected workspace without creating it" {
	run_in_terminal 80 '\033[D\033[B\033[B\033[B\033[Bs\033[D\033[D\033\033' 'timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync preview"*"demo/alpha · Clone"*"demo/beta · Clone"*"> demo"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "dashboard keeps tools available with an empty archive or an unreadable workspace" {
	mv "$NOTES" "$TEST_ROOT/held"
	run_in_terminal 110 '\033[D\033\033' 'timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"0/0 workspaces here"*"Logs"* ]]
	mkdir -p "$NOTES"
	printf '\377' >"$NOTES/workspace.toml"
	run_in_terminal 110 '\033[D\033\033' 'timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"demo · Needs attention"*"Settings"* ]]
}

@test "Left stops at the dashboard and quitting requires a second Escape" {
	run_in_terminal 80 '\033[D\033[B\033[D\033[B\033[B\033[B\n\033[D\033[D\033\033[D\033\033' 'timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Dashboard › demo"*"> demo"*"Quit Engramma?"*"Esc Quit"*"Quit Engramma?"*$'\e[?1049l'* ]]
}

@test "workspace and repository actions keep their contextual pane at 80 columns" {
	"$SYNC" sync --yes demo >/dev/null
	echo edit >"$WORKSPACE/alpha/local-file"
	# Wait for the background scan to populate the panel before opening actions.
	command -v script >/dev/null || skip "script not installed"
	# shellcheck disable=SC2016
	run env -u CI -u NO_COLOR TERM=xterm-256color SHELL=/bin/bash bash -c '
		{
			printf "\033[D\033[B\033[B\033[B\033[B\n\033[B"
			for attempt in {1..300}; do
				grep -q "1 local change" "$HOME/frame" 2>/dev/null && break
				sleep .02
			done
			printf "\t\033[D\033[D\033\033"
		} | script -qfec "stty rows 24 cols 80; timeout 9 \"\$SYNC\" --color never app" "$HOME/frame"
	'
	[ "$status" -eq 0 ]
	# The workspace panel appears on highlight, before expanding the branch.
	[[ "$output" == *"All workspaces + shared"*"2 of 2 repos cloned"*"[ Sync  s ]"* ]]
	[[ "$output" == *"Dashboard › demo"*"develop · ● 1 local change"*"Notes · Memory"*">[ Sync  s ]"* ]]
	[[ "$output" != *"+ edit"* ]]
}

@test "Left from a direct section returns to the dashboard without leaving the app" {
	run_in_terminal 100 '\033[D\033\033' 'timeout 6 "$SYNC" --color never app settings'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Settings"*"engramma › Dashboard"*"Quit Engramma?"*$'\e[?1049l'* ]]
}

@test "sync shows every effect in order on one screen" {
	run_in_terminal 100 '\033[D\033[B\033[B\033[B\033[B\n\033[Bs\t\033[D\033\033' 'timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync preview"*"Code and links"*"demo/alpha · Clone"*"│"*"> alpha"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "Check opens a scoped sync preview and returns without writing when canceled" {
	run_in_terminal 80 '\033[D\033[B\033[B\033[B\033[B\n\033[Bcs\033[D\033[D\033[D\033\033' 'timeout 9 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	local scope="demo › alpha"
	[[ "$output" == *"$scope"*"Check results"*"Sync demo/alpha"*"Check again"*"$scope"*"Sync preview"*"demo/alpha · Clone"*"Check results"*"Sync demo/alpha"* ]]
	[[ "$output" != *"Sync demo/beta"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "Check refreshes the checkout without replacing the sync result" {
	run_in_terminal 100 '\033[D\033[B\033[B\033[B\033[B\n\033[Bcs\033[C\n\033[D\033[D\033[D\033\033' 'timeout 10 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Sync demo/alpha"*"demo › alpha › Sync preview"*"Apply sync to demo/alpha"*"Sync results"*"Sync complete"*"> alpha"* ]]
	[[ "${output##*Sync results}" != *"Check results"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ ! -e "$WORKSPACE/beta" ]
}

@test "narrow dashboard keeps both long target names visible without color" {
	local name=engineering-workspace-for-integration
	mv "$NOTES" "$ENGRAMMA_DIR/workspaces/$name"
	printf '[repos]\ncatalog-service-production = "%s"\n' "$(remote_path alpha)" >"$ENGRAMMA_DIR/workspaces/$name/workspace.toml"
	run_in_terminal 55 '\033[D\033[B\033[B\033[B\033[B\n\033[B\033[C\033[D\033[D\033\033' 'stty rows 12; timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Workspace  engineering-wo…   /   Repo  catalog-servic…"* ]]
	[[ "$output" != *$'\e[38;'* ]]
}

@test "Check offers a preview for an absent workspace without checking out its repos" {
	run_in_terminal 110 '\033[D\033[B\033[Bc/not on this\t\n\033[D\033[D\033[D\033\033' 'timeout 10 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Not on this computer · 1"*"Sync demo"*"demo › Sync preview"*"demo/beta · Clone"*"Check results"* ]]
	[ ! -e "$WORKSPACE" ]
}

# Wait for the PTY to disable canonical reprint before sending Ctrl-R.
run_sync_keys() {
	command -v script >/dev/null || skip "script not installed"
	# shellcheck disable=SC2016
	run env -u CI -u NO_COLOR TERM=xterm-256color SHELL=/bin/bash bash -c '
		{
			for attempt in {1..300}; do
				[[ -e "$HOME/ready" ]] && break
				sleep .01
			done
			printf "\033[D\033[B%b" "$2"
		} | script -qec "stty -icanon -echo cols $1 rows $3; touch \"\$HOME/ready\"; timeout 10 \"\$SYNC\" --color never app" /dev/null
	' _ "$@"
}

@test "typing on the sync screen never leaves Cancel or applies the change" {
	run_sync_keys 80 '\033[B\033[B\033[B\n\033[Bsapply\022\n\033\033' 18
	[ "$status" -eq 0 ]
	[[ "$output" == *"No archive pull, commit or push."* ]]
	[[ "$output" == *">[ Cancel"*"Apply sync to demo/alpha"*"> alpha"* ]]
	[[ "$output" != *">[ Apply sync"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "sync applies only after confirmation and the results include the exact log" {
	run_sync_keys 55 '\033[B\033[B\033[B\n\033[Bs\033[C\n/read the log\t\033\033\033\033[D\033[D\033\033' 12
	[ "$status" -eq 0 ]
	[[ "$output" == *"Apply sync to demo/alpha"*"Sync results"*"Read the log"*"Run ID:"* ]]
	[ -d "$WORKSPACE/alpha/.git" ]
	[ ! -e "$WORKSPACE/beta" ]
}

@test "tree keeps two branches expanded and targets the second workspace" {
	cp -R "$NOTES" "$ENGRAMMA_DIR/workspaces/second"
	run_in_terminal 120 '\033[D\033[B\033[B\033[B\033[B\n\033[B\033[B\033[B\n\033[Bs\033[D\033[D\033[D\033\033' 'stty rows 35; timeout 9 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"▾   demo"*"▾ > second"*"second / alpha"*"Sync preview"*"second/alpha"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "tree searches collapsed repositories and restores the selected parent" {
	run_in_terminal 100 '\033[D\033[B/beta\033\033[D\033[D\033\033' 'timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 matches"*"> beta"*"▾ > demo"*"▸ > demo"* ]]
}

@test "workspace panel shows scoped archive files and opens review without a tree child" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	echo change >>"$NOTES/repo-notes/alpha.md"
	cp -R "$NOTES" "$ENGRAMMA_DIR/workspaces/second"
	run_in_terminal 120 '\033[D\033[B\033[B\033[B\033[Ba\033[D\n\033[B\033[B\033[B\033\033' 'stty rows 32; timeout 9 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 file to save"*"Save demo locally"*"repo-notes/alpha.md"*"> beta"*"▸ > second"* ]]
}

@test "sample app opens isolated data with the archive and its difference ready to review" {
	# The script belongs to the source checkout, not to the packaged program.
	export SAMPLE_APP="$BATS_TEST_DIRNAME/../scripts/sample-app.sh"
	TEST_COLUMNS=150 type_in_terminal 'env ENG_TEST_BINARY="$SYNC" timeout 25 bash "$SAMPLE_APP"' \
		"$(shown 'Wrong Git address')" '\033[D\033[B' "$(shown 'Archive files to send')" '\033[C ' "$(shown 'Run focused tests first.')" ' \033[D\033\033'
	[ "$status" -eq 0 ]
	[[ "$(terminal_text)" == *"3 to save"*"1 to send"*"GitHub"*"example/notes · main"*"Unsaved archive files"*"Archive files to send"*"+ Run focused tests first."* ]]
}

@test "f refreshes the archive state and a failed refresh keeps the previous age" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/other-computer"
	git -C "$TEST_ROOT/other-computer" commit -q --allow-empty -m incoming
	git -C "$TEST_ROOT/other-computer" push -q
	local head
	head="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"

	run_in_terminal 110 '\033[D\033[Bf\033\033' 'timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"0 to receive"*"1 to receive"*"1 commit to receive from remote"* ]]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$head" ]

	touch -d '3 days ago' "$ENGRAMMA_DIR/.git/FETCH_HEAD"
	git -C "$ENGRAMMA_DIR" remote set-url origin "$TEST_ROOT/missing.git"
	run_in_terminal 110 '\033[D\033[Bf\033\033' 'timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"cannot be reached"*"Showing the previous state"* ]]
	[[ "$output" == *"1 to receive"*"as of 3 days ago"* && "$output" != *"just now"* ]]
}

@test "a diverged archive explains the steps and saves without sending" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/other-computer"
	echo there >>"$TEST_ROOT/other-computer/workspaces/demo/repo-notes/alpha.md"
	git -C "$TEST_ROOT/other-computer" commit -qam incoming
	git -C "$TEST_ROOT/other-computer" push -q
	git -C "$ENGRAMMA_DIR" fetch -q
	git -C "$ENGRAMMA_DIR" commit -q --allow-empty -m outgoing
	echo here >>"$NOTES/repo-notes/alpha.md"
	local remote
	remote="$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)"

	run_in_terminal 150 '\033[D\033[Ba\n\033[C\n\033[D\033\033' 'stty rows 30; timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Diverged"*"Sending paused"*"pull --rebase"*"changed on both sides"*"rebase --abort"*"Save demo locally"*"Saved on this computer."* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$remote" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-list --count '@{upstream}..HEAD')" = 2 ]
	[ -z "$(git -C "$ENGRAMMA_DIR" status --porcelain)" ]
}

@test "short settings screens keep the selected value visible and block invisible changes" {
	run_in_terminal 64 '\t\033[F\033[D\033' 'stty rows 9; timeout 6 "$SYNC" --color never app settings'
	[ "$status" -eq 0 ]
	[[ "$(terminal_text)" == *"> "*"basic"* ]]
	run_in_terminal 64 '\t\033[F\n\033[D\033' 'stty rows 5; timeout 6 "$SYNC" --color never app settings'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Enlarge the terminal"* ]]
	run "$SYNC" config get theme
	[ "$output" = auto ]
}

@test "a new workspace explains a wrong name, keeps the draft and writes only after confirmation" {
	local before
	before="$(ls -A "$ENGRAMMA_DIR/workspaces")"
	run_sync_keys 110 'nDemo\n\025sync\n\025demo\n\025studio\n../out\n\025clients/studio\n\n\033.\033.\033\033' 34
	[ "$status" -eq 0 ]
	[[ "$output" == *"lowercase letters, digits"*"'sync' is a name reserved"*"workspace demo already exists"* ]]
	[[ "$output" == *"Enter keeps ~/workspace/studio"*"The directory must be relative to ~/workspace"* ]]
	[[ "$output" == *"~/workspace/clients/studio"*">[ Cancel"*"> clients/studio"*"> studio"*"Quit Engramma?"* ]]
	[[ "$output" != *"Workspace added"* ]]
	[ "$(ls -A "$ENGRAMMA_DIR/workspaces")" = "$before" ]
}

@test "adding a repository explains a repeated one and Esc leaves the list as it was" {
	cp "$NOTES/workspace.toml" "$TEST_ROOT/before"
	run_sync_keys 110 '\033[B\033[B\033[B+https://example.test/alpha.git\n\025https://example.test/gamma.git\n-x\n\025\n\n\033.\033.\033\033' 34
	[ "$status" -eq 0 ]
	[[ "$output" == *"alpha is already in"*"Invalid branch name"*"demo / gamma"*">[ Cancel"*"> demo"* ]]
	cmp "$TEST_ROOT/before" "$NOTES/workspace.toml"
}

@test "a workspace and its first repository are added in a narrow window without color" {
	run_sync_keys 55 'nstudio\n\n\033[C\n+https://example.test/team/gamma.git\n\n\033[C\n\033\033' 12
	[ "$status" -eq 0 ]
	[[ "$output" == *"Enter keeps ~/workspace/studio"*">[ Create workspace"*"Workspace added. Next step: Add repository (+)"* ]]
	[[ "$output" == *"https://example.test/team/gamma.git"*">[ Add repository"*"Repository added. Next step: Sync (s)"* ]]
	[[ "$output" != *$'\e[38;'* && "$output" != *"Enlarge the terminal"* ]]
	[ "$(tail -n 1 "$ENGRAMMA_DIR/workspaces/studio/workspace.toml")" = 'gamma = "https://example.test/team/gamma.git"' ]
}

@test "the app contacts the release server only from Update Engramma" {
	fake_releases
	mkdir -p "$HOME/.local/bin"
	printf '#!/bin/sh\ntouch "%s/contacted"\nexit 7\n' "$TEST_ROOT" >"$HOME/.local/bin/curl"
	chmod +x "$HOME/.local/bin/curl"
	SYNC="$PROGRAM/bin/eng"
	run_in_terminal 110 '\033[D\033[B\033[F\033[A\033[A\033[Br\033\033' 'timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"> Update Engramma"* ]]
	[ ! -e "$TEST_ROOT/contacted" ]
	run_in_terminal 110 '\033[D\033[B/Update\n\n\033\033\033' 'timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Cannot download releases.json"*"$INSTALLED_VERSION stays installed"* ]]
	[ -e "$TEST_ROOT/contacted" ]
}

@test "update asks before installing and does nothing when current" {
	fake_releases
	SYNC="$PROGRAM/bin/eng"
	run_in_terminal 55 '\033[D\033[B/Update\n\n\033\033\033' 'stty rows 12; timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Installed"*"$INSTALLED_VERSION"*"Latest"*"$PUBLISHED_VERSION"*">[ Cancel"*"Quit Engramma?"* ]]
	[[ "$output" != *"Enlarge the terminal"* ]]
	[ "$(cat "$PROGRAM/VERSION")" = "$INSTALLED_VERSION" ]
	echo "$PUBLISHED_VERSION" >"$PROGRAM/VERSION"
	run_in_terminal 55 '\033[D\033[B/Update\n\n\033\033\033' 'stty rows 12; timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Engramma is up to date"*"Quit Engramma?"* && "$output" != *"[ Install"* ]]
}

@test "a failed update shows its reason, keeps the program and returns to the dashboard" {
	fake_releases
	SYNC="$PROGRAM/bin/eng"
	local package
	package="$(echo "$TEST_ROOT/releases/v$PUBLISHED_VERSION"/*.tar.gz)"
	echo damaged >>"$package"
	run_in_terminal 55 '\033[D\033[B/Update\n\033[C\n\n\033\033\033' 'stty rows 12; timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Verifying $PUBLISHED_VERSION"*"Release checksum mismatch"*"$INSTALLED_VERSION stays installed"*"Quit Engramma?"* ]]
	rm "$package"
	run_in_terminal 110 '\033[C\n\n' 'timeout 8 "$SYNC" --color never app update'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Cannot download engramma-$PUBLISHED_VERSION"*"$INSTALLED_VERSION stays installed"* ]]
	[ "$(cat "$PROGRAM/VERSION")" = "$INSTALLED_VERSION" ]
	"$PROGRAM/bin/eng" --version
}

@test "a workspace that cannot be written says why and keeps the answers" {
	export TEST_ROOT
	git -C "$ENGRAMMA_DIR" init -q
	run env -u CI -u NO_COLOR TERM=xterm-256color SHELL=/bin/bash bash -c '
		wait_for() { for ((i = 0; i < 100; i++)); do grep -q "$1" "$TEST_ROOT/frame" 2>/dev/null && sleep 0.2 && return; sleep 0.1; done; }
		{
			wait_for "Shared files"; printf "n"
			wait_for "Name of the workspace"; printf "studio\\n"
			wait_for "Directory of the code"; printf "\\n"
			wait_for "Create workspace"; mkdir "$ENGRAMMA_DIR/workspaces/studio"; printf "\\033[C\\n"
			wait_for "already exists"; printf "\\033"; sleep 0.5; printf "\\033\\033\\033\\033\\033"
		} | timeout 25 script -qefc "stty rows 34 cols 110; \"$SYNC\" --color never app" "$TEST_ROOT/frame"'
	[[ "$output" == *"workspace studio already exists"*"Directory of the code"* && "$output" != *"Workspace added"* ]]
	[ -z "$(ls -A "$ENGRAMMA_DIR/workspaces/studio")" ]
}

past_run() {
	local file="$XDG_STATE_HOME/engramma/logs/$1.log"
	mkdir -p "${file%/*}"
	printf "$3" >"$file"
	touch -d "$2" "$file"
}

# Waits for the end of the scan before typing the last keys.
scanned_app() {
	command -v script >/dev/null || skip "script not installed"
	# shellcheck disable=SC2016
	run env -u CI -u NO_COLOR TERM=xterm-256color SHELL=/bin/bash bash -c '
		{
			printf "\033[D\033[B%b" "$3"
			for attempt in {1..300}; do
				grep -q "Local scan" "$HOME/frame" 2>/dev/null && break
				sleep .02
			done
			printf "%b" "$4"
		} | script -qfec "stty cols $1 rows $2; timeout 9 \"\$SYNC\" --color never app" "$HOME/frame"
	' _ "$@"
}

@test "All workspaces + shared sums what needs attention and the recorded runs" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" remote set-url origin "$(remote_path beta)"
	rm -rf "$XDG_STATE_HOME/engramma/logs"
	past_run 2026-04-19-100000 '9 days ago' 'Engramma · receive\nEngramma · receive · result 0\n'
	past_run 2026-04-20-100000 '4 days ago' 'engramma  check\nWorkspace scope · demo, shared\n ✔ all in place  · 1s\n'
	past_run 2026-04-21-100000 '3 days ago' 'engramma  sync\nWorkspace scope · demo/alpha\nRun outcome · Failed\n'
	past_run 2026-04-22-100000 '2 days ago' 'Engramma · sync · --dry-run plan\nWorkspace scope · demo\nEngramma · sync · result 0\n'
	scanned_app 110 34 '\033[B' '\033\033'
	[ "$status" -eq 0 ]
	[[ "$output" == *"▲ demo/alpha · points to another repository"* ]]
	[[ "$output" == *"Check    ✔ all in place · 4 days ago"*"Sync     ▲ failed · 3 days ago · demo/alpha"* ]]
	[[ "$output" == *"Run history"*"2 of 3 ended well · oldest 9 days ago"* ]]
	[[ "$output" != *"4 days ago · demo"* && "$output" != *"alpha note"* ]]
}

@test "runs that are not recorded are declared absent and the shared files show their own" {
	"$SYNC" sync --yes demo >/dev/null
	rm -rf "$XDG_STATE_HOME/engramma/logs"
	scanned_app 110 34 '\033[B' '\033\033'
	[ "$status" -eq 0 ]
	[[ "$output" == *"No checkout or program issues"* ]]
	[[ "$output" == *"Check    not in the run history"*"Sync     not in the run history"*"Run history"*"not in the run history"* ]]
	[[ "$output" != *"ended well"* ]]
	# A wider check cannot describe the shared files alone.
	run "$SYNC" check --local
	run_in_terminal 110 '\033[D\033[B/shared\033\033\033' 'stty rows 34; timeout 6 "$SYNC" --color never app'
	[[ "$output" == *"> Shared files"*"No check or sync recorded for shared files."* ]]
	run "$SYNC" check shared --local
	run_in_terminal 110 '\033[D\033[B/shared\033\033\033' 'stty rows 34; timeout 6 "$SYNC" --color never app'
	[[ "$output" == *"> Shared files"*"Check    "*"just now"* ]]
}

@test "All workspaces + shared reports settings that are not valid and an unavailable archive" {
	"$SYNC" sync --yes demo >/dev/null
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	printf 'theme = "pink"\n' >"$XDG_CONFIG_HOME/engramma/config.toml"
	scanned_app 110 34 '\033[B' '\033\033'
	[ "$status" -eq 0 ]
	[[ "$output" == *'▲ theme = "pink" in'* ]]
	[[ "$output" != *"nothing found"* ]]
	rm "$XDG_CONFIG_HOME/engramma/config.toml"
	sed -i '1a [agents]\ndefault = ["codex"]' "$ENGRAMMA_DIR/engramma.toml"
	"$SYNC" setup --agents codex --yes >/dev/null 2>&1 || true
	printf 'wrong\n' | tee "$XDG_CONFIG_HOME"/engramma/agent-profiles/* >/dev/null
	scanned_app 110 34 '\033[B' '\033\033'
	[[ "$output" == *"▲ archive status unavailable"* ]]
	[[ "$output" != *"nothing found"* ]]
}

@test "All workspaces + shared reports an archive with new commits on both sides" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add -A
	git -C "$ENGRAMMA_DIR" commit -qm archive
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin main
	git -C "$ENGRAMMA_DIR" commit -q --allow-empty -m theirs
	git -C "$ENGRAMMA_DIR" push -q
	git -C "$ENGRAMMA_DIR" reset -q --hard HEAD~1
	git -C "$ENGRAMMA_DIR" commit -q --allow-empty -m ours
	scanned_app 110 34 '\033[B' '\033\033'
	[ "$status" -eq 0 ]
	[[ "$output" == *"▲ archive needs your decision"* ]]
	[[ "$output" != *"nothing found"* ]]
}

@test "a check of the programs alone does not stand for the whole computer" {
	"$SYNC" sync --yes demo >/dev/null
	"$SYNC" check tools --local >/dev/null
	scanned_app 110 34 '\033[B' '\033\033'
	[[ "$output" == *"Check    "*"just now · tools"* ]]
}

@test "a sync that failed before its targets is the last one" {
	"$SYNC" sync --yes demo >/dev/null
	past_run 2026-04-21-100000 '3 days ago' 'engramma  sync\nWorkspace scope · demo, shared\nRun outcome · Completed\n'
	past_run 2026-04-22-100000 '2 days ago' 'Engramma · sync\nEngramma · sync · result 1\n'
	find "$XDG_STATE_HOME/engramma/logs" -name '*.log' ! -name '2026-04-2*' -delete
	scanned_app 110 34 '\033[B' '\033\033'
	[[ "$output" == *"Sync     ▲ failed · 2 days ago"* ]]

	# Two workspaces on one folder: the scope is known before the refusal.
	cp -r "$NOTES" "$ENGRAMMA_DIR/workspaces/twin"
	printf 'location = "demo"\n' >"$ENGRAMMA_DIR/workspaces/twin/workspace.toml"
	run "$SYNC" sync --yes
	[ "$status" -eq 1 ]
	grep -rq '^Workspace scope · demo, twin, shared' "$XDG_STATE_HOME/engramma/logs"
}

@test "a small window drops the run history before anything else" {
	past_run 2026-04-20-100000 '4 days ago' 'engramma  check\nWorkspace scope · demo, shared\n ✔ all in place  · 1s\n'
	scanned_app 55 12 '\033[B\t' '\033[B\033[B\033[B\033[B\033[B\033[B\033[B\033[D\033\033'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Local scan"*"Last runs"*"Check    ✔ all in place · 4 days ago"* ]]
	[[ "$output" != *"Run history"* && "$output" != *"ended well"* && "$output" != *$'\e[38;'* ]]
}

@test "opening the dashboard and its sums never fetches or writes" {
	"$SYNC" sync --yes demo >/dev/null
	mkdir -p "$TEST_ROOT/spy"
	printf '#!/bin/sh\necho "$*" >>"%s/spy/calls"\nexec %s "$@"\n' "$TEST_ROOT" "$(command -v git)" >"$TEST_ROOT/spy/git"
	chmod +x "$TEST_ROOT/spy/git"
	local before after
	files() { find "$HOME" "$ENGRAMMA_DIR" -type f ! -name frame -printf '%P %s %T@\n' | sort; }
	before="$(files)"
	PATH="$TEST_ROOT/spy:$PATH" scanned_app 110 34 '\033[B' ':\033\033\033'
	[ "$status" -eq 0 ]
	after="$(files)"
	[ "$before" = "$after" ]
	[ -s "$TEST_ROOT/spy/calls" ]
	refute grep -Eq '(^| )(fetch|pull|push|commit|clone)( |$)' "$TEST_ROOT/spy/calls"
}

@test "the command list keeps the selection and has the confirmations of the buttons" {
	local size
	for size in "110 34" "80 24" "55 12"; do
		# shellcheck disable=SC2086
		run_sync_keys ${size% *} '\033[B\033[B\033[B\n\033[B:zz\033\033[D:sync demo\n\033[D\033[D\033\033' ${size#* }
		[ "$status" -eq 0 ]
		[[ "$output" == *"All commands"*"> "*"Sync demo/alpha"*"/ zz · 0 matches"*"> alpha"*"/ sync demo · 1 matches"* ]]
		[[ "${output##*1 matches}" == *"Sync preview"*">[ Cancel"*"> alpha"*"Quit Engramma?"* ]]
		[ ! -e "$WORKSPACE" ]
	done
}

@test "the command list opens sections and leaves the colon to the filter of the tree" {
	run_in_terminal 110 '\033[D\033[B:settings\033[F\n\033[D\033\033' 'stty rows 34; timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Check shared files"*"Appearance & output"*"Quit Engramma?"* ]]
	run_in_terminal 110 '\033[D\033[B/a:b\033\033\033' 'stty rows 34; timeout 6 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"/ a:b · 0 matches"* && "$output" != *"Scan local checkouts again"* ]]
}

@test "an unreadable workspace counts once in the sum" {
	printf '\377' >"$NOTES/workspace.toml"
	scanned_app 110 34 '\033[B' '\033\033'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Local scan"*"▲ demo · "* ]]
	[[ "$output" != *"Code     ▲"* && "$output" != *"nothing found"* ]]
}

@test "repository review never falls back to another repository's changes" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	echo "alpha only" >>"$NOTES/repo-notes/alpha.md"
	run_in_terminal 120 '\033[D\033[B\033[B\033[B\033[B\n\033[B\033[Ba\033[D\033[D\033\033' 'stty rows 36; timeout 9 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Archive actions"*"demo/beta"*"Open whole archive"*"No files available to save"* ]]
	[[ "$output" != *"alpha only"* && "$output" != *"Save demo locally"* ]]
}

@test "dashboard keeps the check tree and remembers the memory warning for its repository" {
	"$SYNC" sync --yes demo >/dev/null
	echo "Example" >"$NOTES/memory/alpha/topic.md"
	cd "$WORKSPACE/alpha"
	run_in_terminal 160 'c\033[D\033[B\033[A\033[D\033\033' 'stty rows 48; timeout 10 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"THIS COMPUTER"*"WORKSPACES"*"TOOLS"* ]]
	[[ "$output" == *"Check results"*"> alpha"*"↑↓ Finding"*"Last check · findings"*"demo/alpha"*"Claude Code may miss"*"[Topic](topic.md)"* ]]
	[[ "${output##*> beta}" == *"Last check · findings"*"Claude Code may miss"* ]]
	[[ "${output##*> beta}" == *"> alpha"* ]]
}

@test "the command palette highlights the actual check target while the tree stays in view" {
	run_in_terminal 126 ':check shared files\n\033[D\033\033' 'stty rows 34; timeout 12 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Check results"*"Complete check · Shared files"*"> Shared files"*"↑↓ Finding"* ]]
}

@test "workspace checks attach memory findings to the owning repository only" {
	"$SYNC" sync --yes demo >/dev/null
	echo Example >"$NOTES/memory/alpha/topic.md"
	run_in_terminal 150 '\033[D\033[B\033[B\033[B\033[Bc\033[D\n\033[B\033[B\033[A\033[D\033\033' 'stty rows 42; timeout 12 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Check results"*"Dashboard › demo › beta"*"Dashboard › demo › alpha"* ]]
	local beta="${output##*Dashboard › demo › beta}"
	[[ "${beta%%Dashboard › demo › alpha*}" != *"Claude Code may miss"* ]]
	local alpha="${beta#*Dashboard › demo › alpha}"
	[[ "${alpha%%Dashboard › demo*}" == *"Last check · findings"*"Claude Code may miss"*"[Topic](topic.md)"* ]]
}

@test "an archive commit to send does not give a clean checkout a check badge" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	"$SYNC" sync --yes demo >/dev/null
	git -C "$ENGRAMMA_DIR" commit --allow-empty -qm unrelated
	cd "$WORKSPACE/alpha"
	run_in_terminal 150 'c\033[D\033\033' 'stty rows 42; timeout 12 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Check results"*"Quit Engramma?"* ]]
	[[ "${output##*Check results}" != *"Last check · findings"*"Sync solves · archive"* ]]
}

@test "Overview puts the blocked checkout first with 55 repositories without color" {
	export SAMPLE_APP="$BATS_TEST_DIRNAME/../scripts/sample-app.sh"
	for size in 155x42 80x24 55x12; do
		export HEIGHT="${size#*x}"
		TEST_COLUMNS="${size%x*}" type_in_terminal 'bash -c '\''stty rows "$HEIGHT"; ENGRAMMA_COLOR=never ENG_TEST_BINARY="$SYNC" timeout 25 bash "$SAMPLE_APP" large'\''' \
			"$(shown 'Review address')" '\033[D\033\033'
		[ "$status" -eq 0 ]
		[[ "$output" == *"Overview"*"12/12 workspaces here · 55 repos registered"*"> platform / worker"*"Wrong Git address"*"Review address"* ]]
		[[ "$output" == *"Sync will skip this checkout"* ]]
		[[ "$output" != *$'\e[38;2;'* ]]
	done
}

@test "switching workspaces and repositories never flashes temporary inspector messages" {
	export SAMPLE_APP="$BATS_TEST_DIRNAME/../scripts/sample-app.sh"
	TEST_COLUMNS=155 type_in_terminal 'env ENGRAMMA_COLOR=never ENG_TEST_BINARY="$SYNC" timeout 25 bash "$SAMPLE_APP"' \
		"$(shown 'Wrong Git address')" '\033[D/platform\n' \
		"$(shown 'Dashboard › platform')" '\033[B' \
		"$(shown 'REPO  platform/gateway')" '\033[B' \
		"$(shown 'Dashboard › platform › worker')" '\033[B' \
		"$(shown 'Dashboard › studio')" '\033[A\033[A' \
		"$(shown 'REPO  platform/gateway' 2)" '\033[C ' \
		"$(shown 'Diff 1/')" ' \033[D\033\033'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Dashboard › platform › gateway"*"Dashboard › platform › worker"*"Dashboard › studio"*"Diff 1/"* ]]
	[[ "$output" != *"Reading changes"* && "$output" != *"Reading difference"* && "$output" != *"Scanning local Git"* ]]
	[[ "$output" != *"Archive · this workspace"* && "$output" != *"Archive · this repository"* ]]
}

@test "offline sample reopens a failed check and recovers the incoming commit" {
	export SAMPLE_APP="$BATS_TEST_DIRNAME/../scripts/sample-app.sh"
	TEST_COLUMNS=155 type_in_terminal 'env ENGRAMMA_COLOR=never ENG_TEST_BINARY="$SYNC" timeout 30 bash "$SAMPLE_APP" offline' \
		"$(shown 'Check again')" 'c' "$(shown 'Check results')" '\033[D' \
		"$(shown 'Preview sync')" '\033[D\033\033'
	[ "$status" -eq 0 ]
	[[ "$output" == *"platform / gateway"*"Check failed · 1 commit to receive"*"Check again"*"Check results"* ]]
	local after="${output##*Check results}"
	[[ "$after" == *"> platform / gateway"*"1 commit to receive"*"Preview sync"* && "$after" != *"Check failed"* ]]
}

@test "dashboard dividers persist on release and fall back on narrow terminals" {
	local saved="$XDG_STATE_HOME/engramma/dashboard-widths"
	run_in_terminal 150 '\033[<35;48;12M\033[<35;48;13M\033[<0;48;12M\033[<32;40;12M\033[<0;40;12m\033[D\033\033' 'stty rows 40; timeout 8 "$SYNC" --color never app --timings'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?1003h'*$'\e[?1003l'*"First dashboard frame"*"Waiting for input"* ]]
	[[ "$output" == *" ┃ "*"Drag left or right to resize columns"*" ║ "*"Resizing columns · Release to save"* ]]
	[ "$(cat "$saved")" = '38 56 143' ]
	run_in_terminal 150 '\033[<35;99;12M\033[<0;99;12M\033[<32;110;12M\033[<0;110;12m\033[D\033\033' 'stty rows 40; timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Drag left or right"*"Resizing columns"* ]]
	[ "$(cat "$saved")" = '38 67 143' ]
	run_in_terminal 80 '\033[D\033\033' 'stty rows 24; timeout 8 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" != *$'\e[?1003h'* && "$output" != *"Timings"* ]]
	[ "$(cat "$saved")" = '38 67 143' ]
}

@test "tree shortcuts expand all branches and collapse to the selected parent" {
	cp -R "$NOTES" "$ENGRAMMA_DIR/workspaces/second"
	run_in_terminal 150 '\033[D]\033[B\033[B\033[B\033[B\033[B\033[B\033[B\033[B[\033\033' 'stty rows 40; timeout 10 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"▾   demo"*"├──   alpha"*"╰──   beta"*"▾   second"*"second › alpha"*"▸ > second"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "tree paging keeps the section gaps and reaches the last row without color" {
	"$SYNC" config set icons ascii
	run_in_terminal 110 '\033[D]\033[6~\033[6~\033[5~\033[5~\033[H\033\033' 'stty rows 24; timeout 10 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"of 12"*"-   demo"*"|-- "*"\-- "*"> Help"*"1-"*"> Overview"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "Overview tabs between findings, commands and tree without changing the owner" {
	export SAMPLE_APP="$BATS_TEST_DIRNAME/../scripts/sample-app.sh"
	TEST_COLUMNS=150 type_in_terminal 'env ENGRAMMA_COLOR=never ENG_TEST_BINARY="$SYNC" timeout 25 bash "$SAMPLE_APP"' \
		"$(shown 'Review address')" '\t\033[C' \
		"$(shown '> [o] Review address')" '\t\033[Z\033[Z\t\n' \
		"$(shown 'Dashboard › platform › worker')" '\033\033[D\033\033'
	[ "$status" -eq 0 ]
	[[ "$output" == *"> [Enter] Open repository"*"> [o] Review address"*"Find in tree"*"> [Enter] Open repository"*"Tab Commands"*"Dashboard › platform › worker"* ]]
}

@test "tree section gaps and row positions stay fixed when the range appears" {
	run_in_terminal 150 '\033[D\033[B\033[B\033[B\033[B]\033[H\033[B[\033\033' 'stty rows 30; timeout 9 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"of 12"* ]]
	printf '%s' "$output" >"$TEST_ROOT/frames"
	"$PYTHON" - "$TEST_ROOT/frames" <<'PY'
import re
import sys
from pathlib import Path

updates = re.findall(r'\x1b\[(\d+);1H(.*?)\x1b\[K', Path(sys.argv[1]).read_text())
tree = [(int(row), text.split('│')[0].strip()) for row, text in updates if '│' in text]
def position(label):
    rows = {row for row, text in tree if label in text}
    assert len(rows) == 1, (label, rows)
    return rows.pop()

assert position('STORAGE') == position('Overview') + 2
assert position('THIS COMPUTER') == position('Archive') + 2
assert position('WORKSPACES') == position('Shared files') + 2
assert position('demo') == position('WORKSPACES') + 1
PY
}
