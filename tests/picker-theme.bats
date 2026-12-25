#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	"$SYNC" sync --yes demo >/dev/null
}

teardown() {
	teardown_sandbox
}

@test "the picker respects the resolved color flag over the light theme" {
	run_in_terminal 100 '\033' 'ENGRAMMA_THEME=light timeout 5 "$SYNC" status --browse --color=never'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Project details"* ]]
	[[ "$output" != *$'\e[38;2;'* && "$output" != *$'\e[7m'* && "$output" != *$'\e[1;36m'* ]]
	[[ "$output" == *$'\e[?25h\e[?1049l'* ]]
}

@test "the light theme colors the picker when enabled" {
	run_in_terminal 100 '\033' 'ENGRAMMA_THEME=light timeout 5 "$SYNC" status --browse --color=always'
	[ "$status" -eq 0 ]
	[[ "$output" == *$'\e[38;2;52;65;158m'"Project details"* ]]
}

@test "check browse lists every repository and filters them with slash" {
	echo draft >"$WORKSPACE/alpha/new.txt"
	echo draft >"$WORKSPACE/beta/new.txt"
	run_in_terminal 110 '/beta\033\033' 'timeout 6 "$SYNC" check demo --browse'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Check diagnostics"*"Workspace · demo"* ]]
	[[ "$output" == *"/ beta · 1 matches"* && "$output" == *"demo/beta status --short"* ]]
	[[ "$output" == *"Checkout at check time"*"work only"*"Next step"* ]]
	[[ "$output" == *"2 local"*"2 repositories"* ]]
	[[ "$output" == *$'\e[?25h\e[?1049l'*"Checked 1 workspace · 2 repositories"* ]]
}

@test "check browse colors problems and keeps a clean repository inspectable" {
	unlink "$WORKSPACE/docs"
	run_in_terminal 110 '/beta\033\033' 'ENGRAMMA_THEME=light timeout 6 "$SYNC" check demo --browse --color=always'
	[ "$status" -eq 1 ]
	[[ "$output" == *$'\e[38;2;17;102;126m'*"Workspace · demo"* ]]
	[[ "$output" == *$'\e[38;2;35;100;48m'*"beta · Clear"* ]]
	[[ "$output" == *"Checkout at check time"*"No diagnostics for this selection."* ]]
}

@test "check browse highlights the problem and local work text in the detail" {
	echo draft >"$WORKSPACE/alpha/new.txt"
	mv "$WORKSPACE/beta" "$TEST_ROOT/beta-checkout"
	run_in_terminal 110 '/alpha\033\033' 'ENGRAMMA_THEME=light timeout 6 "$SYNC" check demo --browse --color=always'
	[ "$status" -eq 1 ]
	[[ "$output" == *"demo › alpha"*$'\e[38;2;121;81;4m'"1 uncommitted file"* ]]

	run_in_terminal 110 '/beta\033\033' 'ENGRAMMA_THEME=light timeout 6 "$SYNC" check demo --browse --color=always'
	[ "$status" -eq 1 ]
	[[ "$output" == *"demo › beta"*$'\e[38;2;17;102;126m'"not cloned"* ]]
}

@test "check browse moves from scan to filtered results in one screen" {
	echo draft >"$WORKSPACE/alpha/new.txt"
	run_in_terminal 100 '!\033' 'timeout 6 "$SYNC" check demo --browse --plain'
	[ "$status" -eq 0 ]
	local opening=$'\e[?1049h' closing=$'\e[?1049l'
	[[ "$output" == *"$opening"*"Running"*'----'*"Check diagnostics"*"Attention only"*"$closing"*"Checked 1 workspace · 2 repositories"* ]]
	[[ "${output#*"$opening"}" != *"$opening"* ]]
}

@test "plain and non-interactive check keep the terminal transcript" {
	for flag in --plain --non-interactive; do
		export flag
		run_in_terminal 100 '' 'ENGRAMMA_VERBOSE=0 timeout 6 "$SYNC" check demo "$flag"'
		[ "$status" -eq 0 ]
		[[ "$output" == *"Checked 1 workspace · 2 repositories"* ]]
		[[ "$output" != *$'\e[?1049h'* ]]
	done
}

@test "repository-scoped JSON only reports the selected checkout" {
	echo draft >"$WORKSPACE/beta/new.txt"
	run "$SYNC" check demo --repo alpha --json
	[ "$status" -eq 0 ]
	[[ "$output" == *'"repo": "alpha"'* ]]
	[[ "$output" != *'"repo": "beta"'* && "$output" != *"1 uncommitted file"* ]]

	run "$SYNC" check demo --repo absent
	[ "$status" -eq 2 ]
	[[ "$output" == *"Unknown repository: 'absent' in demo"* ]]
}

@test "check select rejects non-interactive and JSON use" {
	run "$SYNC" check --select --non-interactive
	[ "$status" -eq 2 ]
	[[ "$output" == *"--select requires an interactive terminal"* ]]

	run "$SYNC" check --select --json
	[ "$status" -eq 2 ]
	[[ "$output" == *"--select cannot be combined with --json"* ]]
}

@test "Ctrl+C during a browse scan restores the terminal before reporting the interruption" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	use_slow_fetch 5
	export TEST_ROOT
	run_in_terminal 100 "" '(for i in $(seq 100); do if [ -e "$TEST_ROOT/slow/fetching" ]; then kill -INT "$(cat "$TEST_ROOT/eng.pid")"; break; fi; sleep 0.1; done) & sh -c "echo \$\$ >\"$TEST_ROOT/eng.pid\"; exec env --default-signal=INT \"$SYNC\" check demo --refresh --browse"; echo "exit $?"'
	[[ "$output" == *$'\e[?1049h'*"Running"*$'\e[?25h\e[?1049l'*"exit 130"* ]]
	[[ "$output" != *"to fix"* ]]
}

@test "check browse rejects redirected output and JSON" {
	run "$SYNC" check demo --browse
	[ "$status" -eq 2 ]
	[[ "$output" == *"--browse requires an interactive terminal"* ]]

	run "$SYNC" check demo --browse --json
	[ "$status" -eq 2 ]
	[[ "$output" == *"--browse cannot be combined with --json"* ]]
}

@test "sync browse shows local checkout actions in one screen without applying them" {
	push_to_remote alpha develop "known update"
	git -C "$WORKSPACE/alpha" fetch --quiet origin
	push_to_remote alpha develop "unknown update"
	echo draft >"$WORKSPACE/beta/new.txt"
	make_remote gamma main-only
	make_remote delta main-only
	git clone --quiet "$(remote_path delta)" "$WORKSPACE/delta"
	printf 'gamma %s\ndelta %s\n' "$(remote_path gamma)" "$(remote_path delta)" >>"$NOTES/repos.txt"
	local before refs opening=$'\e[?1049h' closing=$'\e[?1049l'
	before="$(snapshot)"
	refs="$(git -C "$WORKSPACE/alpha" show-ref)"
	use_slow_fetch 0

	run_in_terminal 110 '!!\033[B\033[B\033[B\033[B\033[D\033' 'ENGRAMMA_VERBOSE=0 timeout 8 "$SYNC" sync demo --dry-run --local --browse --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"$opening"*"Running"*"Sync preview"*"Attention only"* ]]
	[[ "${output#*"$opening"}" != *"$opening"* ]]
	[[ "$output" == *"1 skipped · 1 clone · 1 update · 1 unchanged"* ]]
	[[ "$output" == *"demo/alpha"*"would fast-forward develop"* ]]
	[[ "$output" == *"demo/beta"*"files with uncommitted changes: update skipped"*"Next step"* ]]
	[[ "$output" == *"demo/gamma"*"clones from "* ]]
	[[ "$output" == *"demo/delta"*"No new commits"*"$closing"*"Sync preview"*"dry run finished"* ]]
	[ ! -e "$TEST_ROOT/slow/fetching" ]
	[ "$(git -C "$WORKSPACE/alpha" show-ref)" = "$refs" ]
	[ "$(snapshot)" = "$before" ]
}

@test "sync browse requires a workspace dry run and an interactive terminal" {
	run "$SYNC" sync --yes demo --browse
	[ "$status" -eq 2 ]
	[[ "$output" == *"--browse requires --dry-run"* ]]

	run "$SYNC" sync global --dry-run --browse
	[ "$status" -eq 2 ]
	[[ "$output" == *"--browse works only with workspace sync"* ]]

	run "$SYNC" sync demo --dry-run --browse
	[ "$status" -eq 2 ]
	[[ "$output" == *"--browse requires an interactive terminal"* ]]
}

@test "verbose check details show checks that passed inside the interactive report" {
	run_in_terminal 110 '/workspace\t\033[6~\033[6~\033[D\033\033' 'timeout 6 "$SYNC" check demo -v --browse'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Workspace · demo"*"Passed"*"localhost.demo.test in the hosts file"* ]]
}

@test "help opens above a shell report without leaving its screen" {
	run_in_terminal 110 '?\033\033' 'timeout 6 "$SYNC" check demo --browse --color never'
	[ "$status" -eq 0 ]
	local opening=$'\e[?1049h' closing=$'\e[?1049l'
	[[ "$output" == *"$opening"*"Check diagnostics"*"Offline command reference"*"Check diagnostics"*"$closing"* ]]
	[[ "${output#*"$opening"}" != *"$opening"* && "${output%"$closing"*}" != *"$closing"* ]]
}

@test "the target list scrolls, filters and restores the terminal when canceled" {
	for name in repo-{01..12}; do echo "$name https://example.com/team/$name.git" >>"$NOTES/repos.txt"; done
	run_in_terminal 55 '\n\033[F/repo-07\033\033\033' 'stty rows 11; timeout 6 "$SYNC" --color never check --select'
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 of 15"*"15 of 15"*"/ repo-07 · 1 matches"*"> "*"Repository · repo-07"*"Choose what to check"*$'\e[?25h\e[?1049l'* ]]
	[[ "$output" != *"Check diagnostics"* ]]
}
