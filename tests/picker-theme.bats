#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	"$SYNC" sync demo >/dev/null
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

@test "check browse navigates with horizontal arrows and preserves the filtered selection" {
	echo draft >"$WORKSPACE/alpha/new.txt"
	echo draft >"$WORKSPACE/beta/new.txt"
	run_in_terminal 100 'beta\033[C\033[D\033' 'timeout 6 "$SYNC" check demo --browse --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Check diagnostics"*"2/4 visible"*"Check diagnostics › demo › beta"*"Local check · 1 workspace · 2 repositories"*"Next step"*"demo/beta status --short"*"Checkout at check time"*"main · work only on this computer"*"Check diagnostics"*"2/4 visible"* ]]
	[[ "$output" == *"2 local"*"2 repos"* ]]
	[[ "$output" == *$'\e[?25h\e[?1049l'* ]]
}

@test "check browse colors problems and keeps a clean repository inspectable" {
	unlink "$WORKSPACE/docs"
	run_in_terminal 110 'beta\n\033\033' 'ENGRAMMA_THEME=light timeout 6 "$SYNC" check demo --browse --color=always'
	[ "$status" -eq 1 ]
	[[ "$output" == *$'\e[38;2;164;38;62m'*"To fix"* ]]
	[[ "$output" == *$'\e[38;2;35;100;48m'*"Repository · demo/beta"* ]]
	[[ "$output" == *"Checkout at check time"*"No diagnostics for this repository."* ]]
}

@test "check browse highlights the problem and local work text in the detail" {
	echo draft >"$WORKSPACE/alpha/new.txt"
	mv "$WORKSPACE/beta" "$TEST_ROOT/beta-checkout"
	run_in_terminal 110 'alpha\033[C\033[D\033' 'ENGRAMMA_THEME=light timeout 6 "$SYNC" check demo --browse --color=always'
	[ "$status" -eq 1 ]
	[[ "$output" == *"Check diagnostics › demo › alpha"*$'\e[38;2;121;81;4m'"1 uncommitted file"* ]]

	run_in_terminal 110 'beta\033[C\033[D\033' 'ENGRAMMA_THEME=light timeout 6 "$SYNC" check demo --browse --color=always'
	[ "$status" -eq 1 ]
	[[ "$output" == *"Check diagnostics › demo › beta"*$'\e[38;2;164;38;62m'"not cloned"* ]]
}

@test "check browse moves from scan to filtered results in one screen" {
	echo draft >"$WORKSPACE/alpha/new.txt"
	run_in_terminal 100 '\t\033' 'timeout 6 "$SYNC" check demo --browse --plain'
	[ "$status" -eq 0 ]
	local opening=$'\e[?1049h' closing=$'\e[?1049l'
	[[ "$output" == *"$opening"*"Scanning"*'----'*"Check diagnostics"*"1/3 visible"*"Attention only"*"$closing"*"Checked 1 workspace · 2 repositories"* ]]
	[[ "${output#*"$opening"}" != *"$opening"* ]]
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
	[[ "$output" == *$'\e[?1049h'*"Scanning"*$'\e[?25h\e[?1049l'*"exit 130"* ]]
	[[ "$output" != *"visible"* ]]
}

@test "check browse rejects redirected output and JSON" {
	run "$SYNC" check demo --browse
	[ "$status" -eq 2 ]
	[[ "$output" == *"--browse requires an interactive terminal"* ]]

	run "$SYNC" check demo --browse --json
	[ "$status" -eq 2 ]
	[[ "$output" == *"--browse cannot be combined with --json"* ]]
}
