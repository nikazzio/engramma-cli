#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
}

teardown() {
	teardown_sandbox
}

@test "eng app opens the command menu and Escape restores the terminal" {
	run_in_terminal 110 '\033' 'timeout 6 "$SYNC" app'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[?1049h'*"Engramma"*"Archive ·"*"No upstream configured"*"Sync"*"Check"*"Run history"*"Settings"*"Help"*$'\e[?1049l'* ]]
	[[ "$output" != *"Inspect workspace status"* ]]
	[ ! -e "$WORKSPACE" ]
}

@test "bare eng and direct commands stay in the shell on a color terminal" {
	for command in "" "check" "sync demo --dry-run" "sync demo --repo alpha" "sync"; do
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
		run_in_terminal 110 '\033[C\033[C\033[C\033[B\033[C\033[F\033[C\033[D\033[D\033[D\033[D\033[D\033' 'ENGRAMMA_THEME="$theme" timeout 8 "$SYNC" app'
		[ "$status" -eq 0 ]
		local start=$'\e[?1049h' end=$'\e[?1049l'
		[[ "${output#*"$start"}" != *"$start"* && "${output%*"$end"}" != *"$end"* ]]
		[[ "$output" == *"Engramma › Sync"*"Archive ·"*"Engramma › Sync › Choose a workspace › demo"*"Engramma › Sync preview"*"Engramma › Sync › Review sync selection"*"demo/alpha"*"Engramma › Sync preview"* ]]
		local accent=$'\e[7m\e[1m\e[38;2;52;65;158m>'
		if [[ "$theme" == mocha ]]; then accent=$'\e[7m\e[1m\e[38;2;180;190;254m>'; fi
		[[ "$output" == *"$accent Sync"*"$accent Choose a workspace"*"$accent Repository · alpha"*"$accent Review and apply sync"*"$accent Cancel"* ]]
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
	"$SYNC" sync demo >/dev/null
	run_in_terminal 110 '\033[C\033[B\033[C\033' 'timeout 6 "$SYNC" check --select'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Choose what to check"*"Entire workspace · demo"*"Repository · alpha"*"Check diagnostics"*"1 repo"* ]]
}

@test "app check reaches a scoped report in a short narrow colorless terminal" {
	"$SYNC" sync demo >/dev/null
	run_in_terminal 55 '\033[B\n\033[C\033[B\033[C\033[D\033[D\033[D\033[D\033' 'stty rows 12; timeout 6 "$SYNC" --color never app check'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Local diagnostics"*"Repository · alpha"*"Check diagnostics"*"1 repo"* ]]
	[[ "$output" != *$'\e[38;'* ]]
	[[ "$output" == *$'\e[?1049l'* ]]
}

@test "an action launched from home returns to the command menu" {
	mkdir -p "$XDG_STATE_HOME/engramma/logs"
	echo "Latest run details" >"$XDG_STATE_HOME/engramma/logs/2026-04-19-123456.log"
	run_in_terminal 110 'Run history\n\033[C\033[B\033[C\033[D\033[D\033[D\033' 'timeout 6 "$SYNC" app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Engramma"*"Run history"*"Latest run details"*"Engramma"*$'\e[?1049l'* ]]
}

@test "app settings previews and saves a supported appearance preference" {
	run_in_terminal 110 '\033[C\033[C\033[B\033[B\n\033[B\n\033[D\033' 'timeout 6 "$SYNC" app settings'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Appearance & output"*"Preview appearance"*"Effective: light"*"Save theme preference"* ]]
	run "$SYNC" config get theme
	[ "$output" = light ]
}

@test "offline help filters topics and opens from a sync screen" {
	run_in_terminal 110 'dry-run\n\033[D\033' 'timeout 6 "$SYNC" app help'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Offline command reference"*"Help › eng sync"*"Example: eng sync demo --dry-run --browse"* ]]
	run_in_terminal 110 '?\033[D\033' 'timeout 6 "$SYNC" app sync'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Help › eng sync"*"A real sync checks"*"remote again."* ]]
}

@test "app search reads the same notes as the direct command" {
	run_in_terminal 110 '\n\nalpha note\n\033[C\033[D\033[D\033[D\033[D\033' 'timeout 6 "$SYNC" app search'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Search results"*"workspaces/demo/repo-notes/alpha.md:1"*"alpha note"* ]]
	run "$SYNC" search "alpha note" --workspace demo --scope notes
	[ "$status" -eq 0 ]
	[[ "$output" == *"workspaces/demo/repo-notes/alpha.md:1"*"alpha note"* ]]
}

@test "app adds a literal note in the selected repo with local confirmation" {
	run_in_terminal 110 '\033[C\033[B\033[CRelease check?\n\033[B\n\033[D\033[D\033' 'timeout 6 "$SYNC" app note'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Confirm note"*"Save note locally"*"Note saved"*"eng save demo"* ]]
	run "$SYNC" search "Release check?" --workspace demo --scope notes
	[ "$status" -eq 0 ]
	[[ "$output" == *"workspaces/demo/repo-notes/alpha.md"*"Release check?"* ]]
}

@test "a canceled note confirmation restores the draft and Escape returns to its target" {
	run_in_terminal 55 '\n\033[B\nNot saved\n\033[D\033[D\033[D\033' 'stty rows 12; timeout 6 "$SYNC" --color never app note'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Confirm note"*"Add note"*"> Not saved"*"> Repository · alpha"* ]]
	! grep -q 'Not saved' "$ENGRAMMA_DIR/workspaces/demo/repo-notes/alpha.md"
}

@test "canceling an appearance preview restores the selected choice and category" {
	run_in_terminal 110 '\n\n\033[B\033[B\n\033[D\033[D\033[D\033' 'timeout 6 "$SYNC" app settings'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Preview appearance"*"Choose theme"*"> light"*"Settings › Appearance & output"*"> theme"*"> Appearance & output"* ]]
	run "$SYNC" config get theme
	[ "$output" != light ]
}

@test "app branch cleanup requires explicit selection and confirmation" {
	"$SYNC" sync demo >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/finished
	run_in_terminal 110 '\n\n\033[B\n\033[F\n\033[B\n \n\033[D\033[D\033[D\033[D\033' 'timeout 9 "$SYNC" app sync'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Local branches › alpha"*"issue/finished"*"Confirm branch cleanup"*"Keep local branches"*"Sync results"* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/finished
}
