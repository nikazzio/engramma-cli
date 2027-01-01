#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	SHARED="$ENGRAMMA_DIR/shared"
	export TEST_ROOT FAKE_DONE="$TEST_ROOT/installed" FAKE_MISE_LOG="$TEST_ROOT/mise.log" FAKE_MISE_LS="$TEST_ROOT/mise-ls.json"
	mkdir -p "$SHARED/mise" "$TEST_ROOT/bin" "$FAKE_DONE"
	printf '[tools]\nnode = "22"\njq = "1.7.1"\n' >"$SHARED/mise/config.toml"
	printf '[tools]\nphp = "8.3"\n' >"$NOTES/mise.toml"
	touch "$FAKE_DONE/node"
	list_programs node:22:"$SHARED/mise/config.toml" jq:1.7.1:"$SHARED/mise/config.toml" \
		php:8.3:"$NOTES/mise.toml" stranger:1:"$TEST_ROOT/other/mise.toml"
	# A mise that remembers what it installed. FAKE_FAIL names programs it cannot
	# download, FAKE_LIE those it reports as installed without installing them and
	# FAKE_SLOW those whose download does not end by itself.
	cat >"$ENGRAMMA_MISE" <<'EOF'
#!/bin/sh
case "$1" in
	ls)
		sed_args=""
		for file in "$FAKE_DONE"/*; do sed_args="$sed_args;s/@${file##*/}@/true/g"; done
		sed -e "${sed_args#;}" -e 's/@[a-z]*@/false/g' "$FAKE_MISE_LS"
		;;
	install)
		shift
		echo "$*" >>"$FAKE_MISE_LOG"
		for request; do
			case " $FAKE_FAIL " in *" ${request%@*} "*) echo "mise ERROR cannot download ${request%@*}" >&2; exit 1 ;; esac
		done
		for request; do
			case " $FAKE_SLOW " in *" ${request%@*} "*) touch "$TEST_ROOT/downloading"; sleep 15 ;; esac
			case " $FAKE_LIE " in *" ${request%@*} "*) ;; *) touch "$FAKE_DONE/${request%@*}" ;; esac
		done
		;;
esac
exit 0
EOF
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
	"$SYNC" sync --yes demo --repo alpha >/dev/null
	ln -s "$NOTES/mise.toml" "$WORKSPACE/mise.toml"
}

teardown() {
	teardown_sandbox
}

# name:version:file for every program that mise knows.
list_programs() {
	local entry rest
	for entry in "$@"; do
		rest="${entry#*:}"
		printf '"%s": [{"version": "%s", "requested_version": "%s", "installed": @%s@, "source": {"path": "%s"}}]\n' \
			"${entry%%:*}" "${rest%%:*}" "${rest%%:*}" "${entry%%:*}" "${rest#*:}"
	done | paste -sd, | sed 's/^/{/;s/$/}/;s/, *"\([a-z-]*\)": \[/,\n"\1": [/g' >"$FAKE_MISE_LS"
}

# Sends a signal to eng as soon as a slow download starts.
interrupt_download() {
	local signal="$1"
	shift
	rm -f "$TEST_ROOT/downloading" "$FAKE_MISE_LOG"
	SECONDS=0
	run bash -c '
		(for ((i = 0; i < 100; i++)); do
			if [ -e "$TEST_ROOT/downloading" ]; then kill -"$1" "$(cat "$TEST_ROOT/eng.pid")"; break; fi
			sleep 0.1
		done) &
		echo $$ >"$TEST_ROOT/eng.pid"
		shift
		exec env --default-signal=INT,TERM "$SYNC" "$@" 2>"$TEST_ROOT/errors"' _ "$signal" "$@"
	[ "$SECONDS" -lt 10 ]
	refute pgrep -f "$ENGRAMMA_MISE install" >/dev/null
}

@test "links the mise.toml of a workspace into its folder" {
	[ "$(readlink "$WORKSPACE/mise.toml")" = "$NOTES/mise.toml" ]
	[ -z "$(git -C "$WORKSPACE/alpha" status --porcelain)" ]
}

@test "check lists the missing programs of its target and names the sync that installs them" {
	run "$SYNC" check demo --local
	[ "$status" -eq 1 ]
	[[ "$output" == *"php 8.3 not installed"*"eng sync demo"* && "$output" != *"jq"* ]]
	run "$SYNC" check shared --local
	[ "$status" -eq 1 ]
	[[ "$output" == *"jq 1.7.1 not installed"*"eng sync shared"* && "$output" != *"php"* ]]
	run "$SYNC" check --local
	[[ "$output" == *"jq 1.7.1 not installed"* && "$output" == *"php 8.3 not installed"* ]]
	run "$SYNC" check demo --repo alpha --local
	[[ "$output" != *"php"* ]]
	[ ! -e "$FAKE_MISE_LOG" ]
}

@test "check tools covers every list and nothing else" {
	run "$SYNC" check tools
	[ "$status" -eq 1 ]
	[[ "$output" == *"jq 1.7.1"* && "$output" == *"php 8.3"* && "$output" == *"node 22"* ]]
	[[ "$output" != *"stranger"* && "$output" != *"uncommitted"* ]]
	run "$SYNC" check tools demo
	[ "$status" -eq 2 ]
	[[ "$output" == *"tools must be used alone"* ]]
	run "$SYNC" new tools
	[ "$status" -ne 0 ]
	touch "$FAKE_DONE/jq" "$FAKE_DONE/php"
	run "$SYNC" check tools
	[ "$status" -eq 0 ]
}

@test "a workspace sync plans and installs its own programs after sending the archive" {
	echo "new note" >>"$NOTES/docs/guide.md"
	run "$SYNC" sync demo --dry-run
	[[ "$output" == *"Push private archive"*"Install programs with mise"*"demo · install php 8.3"* && "$output" != *"jq"* ]]
	[ ! -e "$FAKE_MISE_LOG" ]
	run "$SYNC" sync demo --yes
	[ "$status" -eq 0 ]
	[[ "$output" == *"installed php 8.3"* ]]
	[ "$(cat "$FAKE_MISE_LOG")" = "php@8.3" ]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" ]
	run "$SYNC" sync demo --yes
	[ "$(cat "$FAKE_MISE_LOG")" = "php@8.3" ]
}

@test "a repository sync and the session start never install programs" {
	run "$SYNC" sync demo --repo alpha --yes
	[ "$status" -eq 0 ]
	"$SYNC" config set session_start update >/dev/null
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/publisher"
	echo 'ruby = "3"' >>"$TEST_ROOT/publisher/shared/mise/config.toml"
	git -C "$TEST_ROOT/publisher" commit -qam "Add ruby"
	git -C "$TEST_ROOT/publisher" push -q
	run "$SYNC" session-start
	[ "$status" -eq 0 ]
	grep -q ruby "$SHARED/mise/config.toml"
	[ ! -e "$FAKE_MISE_LOG" ]
}

@test "sync shared installs the shared programs, sync tools installs every list" {
	run "$SYNC" sync shared --dry-run
	[[ "$output" == *"install jq 1.7.1"* && "$output" != *"php"* ]]
	run "$SYNC" sync tools
	[ "$status" -eq 1 ]
	[[ "$output" == *"install jq 1.7.1"*"install php 8.3"*"Nothing changed"* ]]
	[ ! -e "$FAKE_MISE_LOG" ]
	run "$SYNC" sync tools --yes
	[ "$status" -eq 0 ]
	[ "$(cat "$FAKE_MISE_LOG")" = $'jq@1.7.1\nphp@8.3' ]
	run "$SYNC" sync tools --yes
	[[ "$output" == *"Every program is installed"* ]]

	rm "$FAKE_DONE/jq" "$FAKE_DONE/php" "$FAKE_MISE_LOG"
	run "$SYNC" sync shared --yes
	[ "$(cat "$FAKE_MISE_LOG")" = "jq@1.7.1" ]
}

@test "one failed download leaves the other programs and the sync in place" {
	printf '[tools]\nphp = "8.3"\nbroken = "1"\n' >"$NOTES/mise.toml"
	list_programs php:8.3:"$NOTES/mise.toml" broken:1:"$NOTES/mise.toml"
	export FAKE_FAIL=broken
	run "$SYNC" sync demo --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"installed php 8.3"* && "$output" == *"cannot install broken 1: cannot download broken"* ]]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" ]
}

@test "JSON reports the planned and installed programs" {
	run bash -c '"$0" sync demo --json 2>/dev/null' "$SYNC"
	[ "$status" -eq 1 ]
	[ "$("$PYTHON" -c 'import json,sys; d=json.load(sys.stdin); p=d["programs"]; print(d["applied"], p[0]["status"], p[0]["message"])' <<<"$output")" = "False planned install php 8.3" ]
	run bash -c '"$0" sync tools --yes --json 2>/dev/null' "$SYNC"
	[ "$status" -eq 0 ]
	"$PYTHON" -c 'import json,sys; d=json.load(sys.stdin); assert d["format"]=="engramma.sync-tools" and d["applied"]; assert {r["message"] for r in d["results"]} == {"node 22", "installed jq 1.7.1", "installed php 8.3"}, d' <<<"$output"
}

@test "a received list that adds a program needs a new approval" {
	touch "$FAKE_DONE/php"
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/publisher"
	echo 'ruby = "3"' >>"$TEST_ROOT/publisher/workspaces/demo/mise.toml"
	git -C "$TEST_ROOT/publisher" commit -qam "Add ruby"
	git -C "$TEST_ROOT/publisher" push -q
	# This mise knows ruby only once the list has arrived.
	sed -i 's#^case "$1" in#[ "$1" = ls ] \&\& ! grep -q ruby "'"$NOTES"'/mise.toml" \&\& { echo "{}"; exit 0; }\n&#' "$ENGRAMMA_MISE"
	list_programs ruby:3:"$NOTES/mise.toml"
	run_in_terminal 120 'y\nn\n' 'timeout 20 "$SYNC" sync demo'
	[[ "$output" == *"[y/N]"*"The archive changed"*"install ruby 3"*"[y/N]"*"Nothing changed"* ]]
	[ ! -e "$FAKE_MISE_LOG" ]
}

@test "the plan of an absent workspace already lists its programs" {
	rm -rf "$WORKSPACE"
	run "$SYNC" sync demo --dry-run
	[[ "$output" == *"install php 8.3"* ]]
}

@test "programs outside mise are reported with their command, never installed" {
	archive_table requires 'missing-here = "touch \"$HOME/ran\""'
	MANIFEST="$NOTES/workspace.toml" archive_table requires 'missing-too = "private purpose"'
	run_in_terminal 120 'y\ny\ny\n' 'timeout 20 "$SYNC" sync shared'
	[[ "$output" == *"missing-here not installed"*'touch "$HOME/ran"'* && "$output" != *"is missing: run"* ]]
	[ ! -e "$HOME/ran" ]
	run "$SYNC" check demo --local
	[[ "$output" == *"missing-too not installed · private purpose"* ]]
	run bash -c '"$0" check --local --json 2>/dev/null' "$SYNC"
	[[ "$output" == *"missing-here not installed"* && "$output" != *'$HOME/ran'* && "$output" != *"private purpose"* ]]
}

@test "a missing mise is a problem, with the command that installs it" {
	export ENGRAMMA_MISE="$TEST_ROOT/nobody/mise"
	for target in shared demo tools; do
		run "$SYNC" check "$target" --local
		[ "$status" -eq 1 ]
		[[ "$output" == *"mise not installed"*"curl https://mise.run | sh"* ]]
	done
	run "$SYNC" sync shared --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"mise not installed"*"curl https://mise.run | sh"* ]]
	[ ! -e "$FAKE_MISE_LOG" ]
	run bash -c '"$SYNC" check --local --json 2>/dev/null'
	[ "$(grep -c '"message": "mise not installed' <<<"$output")" = 1 ]
}

@test "sync tools asks only when there is something to install" {
	touch "$FAKE_DONE/jq" "$FAKE_DONE/php"
	run_in_terminal 120 '' 'timeout 20 "$SYNC" sync tools'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Every program is installed"* && "$output" != *"[y/N]"* ]]

	# A list that arrives with the archive still needs an answer.
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/publisher"
	echo 'ruby = "3"' >>"$TEST_ROOT/publisher/workspaces/demo/mise.toml"
	git -C "$TEST_ROOT/publisher" commit -qam "Add ruby"
	git -C "$TEST_ROOT/publisher" push -q
	sed -i 's#^case "$1" in#[ "$1" = ls ] \&\& ! grep -q ruby "'"$NOTES"'/mise.toml" \&\& { echo "{}"; exit 0; }\n&#' "$ENGRAMMA_MISE"
	list_programs ruby:3:"$NOTES/mise.toml"
	run_in_terminal 120 'n\n' 'timeout 20 "$SYNC" sync tools'
	[[ "$output" == *"install ruby 3"*"[y/N]"*"Nothing changed"* && "$output" != *"new plan"* ]]
	[ ! -e "$FAKE_MISE_LOG" ]

	export ENGRAMMA_MISE="$TEST_ROOT/nobody/mise"
	run_in_terminal 120 '' 'timeout 20 "$SYNC" sync tools'
	[ "$status" -eq 1 ]
	[[ "$output" == *"mise not installed"* && "$output" != *"[y/N]"* ]]
}

@test "Ctrl+C stops the installation without trying the other programs" {
	printf '[tools]\njq = "1.7.1"\nrg = "14"\n' >"$SHARED/mise/config.toml"
	printf '[tools]\nphp = "8.3"\nrg = "14"\n' >"$NOTES/mise.toml"
	git -C "$ENGRAMMA_DIR" commit -qam "Two programs for each list"
	git -C "$ENGRAMMA_DIR" push -q
	export FAKE_SLOW=rg
	for target in shared tools demo; do
		rm -f "$FAKE_DONE"/{jq,php,rg}
		if [ "$target" = demo ]; then
			list_programs php:8.3:"$NOTES/mise.toml" rg:14:"$NOTES/mise.toml"
		else
			list_programs jq:1.7.1:"$SHARED/mise/config.toml" rg:14:"$SHARED/mise/config.toml"
		fi
		interrupt_download INT sync "$target" --yes
		[ "$status" -eq 130 ]
		[ "$(wc -l <"$FAKE_MISE_LOG")" -eq 1 ]
		[[ "$output" == *"installed "*"cannot install rg 14: interrupted"* ]]
		grep -q "Sync interrupted" "$TEST_ROOT/errors"
		run "$SYNC" log
		[[ "$output" == *"cannot install rg 14: interrupted"* ]]
	done
	interrupt_download TERM sync demo --yes
	[ "$status" -eq 143 ]
	list_programs jq:1.7.1:"$SHARED/mise/config.toml" rg:14:"$SHARED/mise/config.toml"
	interrupt_download TERM sync shared --yes
	[ "$status" -eq 143 ]
}

@test "a second Ctrl+C keeps the programs already installed in the results" {
	printf '[tools]\njq = "1.7.1"\nrg = "14"\n' >"$SHARED/mise/config.toml"
	list_programs jq:1.7.1:"$SHARED/mise/config.toml" rg:14:"$SHARED/mise/config.toml"
	sed -i 's#^	ls)#&\n		[ ! -e "$TEST_ROOT/downloading" ] || { touch "$TEST_ROOT/reading"; sleep 1; }#' "$ENGRAMMA_MISE"
	export FAKE_SLOW=rg TEST_ROOT
	# The terminal sends each Ctrl+C to the whole foreground group.
	run env -u CI TERM=xterm-256color bash -c '
		wait_for() { for ((i = 0; i < 100; i++)); do [ -e "$TEST_ROOT/$1" ] && return; sleep 0.1; done; }
		{ wait_for downloading; printf "\003"; wait_for reading; sleep 0.2; printf "\003"; sleep 2; } |
			timeout 15 script -qefc "\"$SYNC\" sync shared --yes" /dev/null'
	[ "$status" -eq 130 ]
	[[ "$output" == *"installed jq 1.7.1"*"cannot install rg 14: interrupted"* ]]
}

@test "a process left behind by an installer does not hold the sync" {
	sed -i 's#^	install)#&\n		sleep 20 \& echo $! >"$TEST_ROOT/left"#' "$ENGRAMMA_MISE"
	SECONDS=0
	run bash -c '"$SYNC" sync tools --yes >"$TEST_ROOT/result" 2>&1 3>&-'
	kill "$(cat "$TEST_ROOT/left")"
	[ "$status" -eq 0 ]
	[ "$SECONDS" -lt 10 ]
	grep -q "installed php 8.3" "$TEST_ROOT/result"
}

@test "Ctrl+C while a shared sync receives the archive says what happened" {
	use_slow_fetch 15
	for target in shared tools; do
		rm -f "$TEST_ROOT/slow/fetching"
		run bash -c '
			(for ((i = 0; i < 100; i++)); do
				if [ -e "$TEST_ROOT/slow/fetching" ]; then kill -INT "$(cat "$TEST_ROOT/eng.pid")"; break; fi
				sleep 0.1
			done) &
			echo $$ >"$TEST_ROOT/eng.pid"
			exec env --default-signal=INT "$SYNC" sync "$1" --yes' _ "$target"
		[ "$status" -eq 130 ]
		[[ "$output" == *"Sync interrupted"* ]]
		run "$SYNC" log
		[[ "$output" == *"Sync interrupted"* ]]
	done
}

@test "the JSON of an interrupted sync lists the programs" {
	export FAKE_SLOW=php
	interrupt_download INT sync demo --yes --json
	[ "$status" -eq 130 ]
	"$PYTHON" -c 'import json,sys; d=json.load(sys.stdin); assert d["interrupted"]; assert [p["message"] for p in d["programs"]] == ["cannot install php 8.3: interrupted"], d' <<<"$output"
	interrupt_download TERM sync tools --yes --json
	[ "$status" -eq 143 ]
	"$PYTHON" -c 'import json,sys; d=json.load(sys.stdin); assert d["interrupted"] and d["exit_status"] == 143, d' <<<"$output"
}

@test "Ctrl+C during an installation in the app shows the results and goes back" {
	export TEST_ROOT
	for keys in '\033[B' '\033[B\033[B\033[B'; do
		rm -f "$TEST_ROOT/downloading" "$TEST_ROOT/frame"
		FAKE_SLOW="jq php" KEYS="$keys" run env -u CI -u NO_COLOR TERM=xterm-256color SHELL=/bin/bash bash -c '
			wait_for() { for ((i = 0; i < 100; i++)); do eval "$1" && return; sleep 0.1; done; }
			{
				printf "\033[D\033[B$KEYS"; printf "s\033[C\n"
				wait_for "[ -e \"\$TEST_ROOT/downloading\" ]"; printf "\003"
				wait_for "grep -q \"cannot install\" \"\$TEST_ROOT/frame\""; printf "\033"
				wait_for "grep -q \"Last sync interrupted\" \"\$TEST_ROOT/frame\""; printf "\033\033"
			} | timeout 30 script -qefc "stty rows 34 cols 110; \"$SYNC\" --color never app" "$TEST_ROOT/frame"
		'
		[ "$status" -eq 0 ]
		[[ "$output" == *"Sync interrupted"*"interrupted"*"Last sync interrupted"* ]]
	done
}

@test "a program is installed only when mise lists it afterwards" {
	export FAKE_LIE="php"
	run "$SYNC" sync demo --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot install php 8.3: mise did not install it"* && "$output" != *"installed php"* ]]
	printf '[tools]\nphp = "8.3"\nrg = "14"\n' >"$NOTES/mise.toml"
	list_programs php:8.3:"$NOTES/mise.toml" rg:14:"$NOTES/mise.toml"
	run "$SYNC" sync demo --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot install php 8.3: mise did not install it"* && "$output" == *"installed rg 14"* ]]
}

@test "a program in two lists is installed once" {
	printf '{"jq": [{"version": "1.7.1", "requested_version": "1.7.1", "installed": @jq@, "source": {"path": "%s"}}, {"version": "1.7.1", "requested_version": "1.7.1", "installed": @jq@, "source": {"path": "%s"}}]}\n' \
		"$SHARED/mise/config.toml" "$NOTES/mise.toml" >"$FAKE_MISE_LS"
	run "$SYNC" sync tools --yes
	[ "$status" -eq 0 ]
	[ "$(cat "$FAKE_MISE_LOG")" = "jq@1.7.1" ]
	rm "$FAKE_DONE/jq" "$FAKE_MISE_LOG"
	FAKE_FAIL=jq run "$SYNC" sync tools --yes
	[ "$status" -eq 1 ]
	[ "$(cat "$FAKE_MISE_LOG")" = "jq@1.7.1" ]
}

@test "the command to copy stays on one line in a narrow terminal" {
	local command="curl -fsSL https://example.com/a/rather/long/address/of/an/installer.sh | sudo bash -s -- --prefix /usr/local"
	archive_table requires "missing-here = \"$command\""
	run_in_terminal 55 '\033[D\033[B/Shared fil\tcy\033\033\033\033\033\033\033' 'stty rows 12; timeout 20 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Copy the command"*"$command"* ]]

	archive_table requires 'missing-here = "install\u001b[8m-hidden"'
	run "$SYNC" check shared --local
	[ "$status" -eq 1 ]
	[[ "$output" == *"engramma.toml, line "*"requires.missing-here: control characters are not allowed"* && "$output" != *hidden* ]]
}

@test "a list that mise cannot read is a problem and the other lists still install" {
	sed -i 's#^case "$1" in#[ "$1" = ls ] \&\& [ "$PWD" = "'"$WORKSPACE"'" ] \&\& { echo "mise ERROR Config files in x are not trusted." >\&2; exit 1; }\n&#' "$ENGRAMMA_MISE"
	run "$SYNC" sync tools --yes
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot read the programs in"*"not trusted"*"mise trust"* ]]
	[ "$(cat "$FAKE_MISE_LOG")" = "jq@1.7.1" ]
}

@test "the app shows missing programs, installs them with sync and gives a command to copy" {
	archive_table requires 'missing-here = "sudo apt install missing-here"'
	run_in_terminal 140 '\033[D\033[B\033[B\033[B\033[Bs\033[C\n\033[D\033\033' 'stty rows 40; timeout 20 "$SYNC" --color never app'
	[ "$status" -eq 0 ]
	[[ "$output" == *"1 program to install"* && "$output" == *"Install programs with mise"* && "$output" == *"installed php 8.3"* ]]
	[ "$(cat "$FAKE_MISE_LOG")" = "php@8.3" ]
	run_in_terminal 140 '\033[D\033[B/Shared fil\tcy\033\033\033\033\033' 'stty rows 40; timeout 20 "$SYNC" --color never app'
	[[ "$output" == *"Install it yourself"*"sudo apt install missing-here"* && "$output" == *"Show command to copy"*"Copy the command"* ]]
}

@test "setup from a clone leaves the programs to a sync" {
	list_programs jq:1.7.1:"$HOME/clone/shared/mise/config.toml"
	unset ENGRAMMA_DIR
	run "$SYNC" setup --yes "file://$TEST_ROOT/archive.git" "$HOME/clone"
	[ "$status" -eq 0 ]
	[[ "$output" == *"jq 1.7.1 not installed"* ]]
	[ ! -e "$FAKE_MISE_LOG" ]
}

@test "detach turns the mise.toml of a workspace into a copy" {
	run "$SYNC" detach --yes demo
	[ "$status" -eq 0 ]
	[ ! -L "$WORKSPACE/mise.toml" ]
	grep -q 'php = "8.3"' "$WORKSPACE/mise.toml"
}

@test "check finds the required programs installed with mise, outside the PATH of the shell" {
	mkdir -p "$TEST_ROOT/mise-bin"
	printf '#!/bin/sh\nexit 0\n' >"$TEST_ROOT/mise-bin/missing-here"
	chmod +x "$TEST_ROOT/mise-bin/missing-here"
	archive_table requires 'missing-here = ""'
	sed -i "s#^case .*#[ \"\$1\" = env ] \&\& echo \"export PATH='$TEST_ROOT/mise-bin:\$PATH'\"\n&#" "$ENGRAMMA_MISE"
	unset ENGRAMMA_NO_MISE
	run "$SYNC" check shared --local
	[[ "$output" == *"missing-here"*"OK"* && "$output" != *"missing-here not installed"* ]]
}

@test "Ctrl+C during a download keeps the outcome of a failed push and its retry" {
	export FAKE_SLOW=php
	echo "new note" >>"$NOTES/docs/guide.md"
	printf '#!/bin/sh\nexit 1\n' >"$TEST_ROOT/archive.git/hooks/pre-receive"
	chmod +x "$TEST_ROOT/archive.git/hooks/pre-receive"
	interrupt_download INT sync demo --yes
	[ "$status" -eq 130 ]
	grep -q "Archive push failed. Send the saved commits" "$TEST_ROOT/errors"
	if grep -q "outcome unknown" "$TEST_ROOT/errors"; then return 1; fi
	rm "$TEST_ROOT/archive.git/hooks/pre-receive"
	local retry
	retry="$(basename "$XDG_STATE_HOME"/engramma/logs/*.retry .retry)"
	run "$SYNC" save --push-only --run "$retry"
	[ "$status" -eq 0 ]
	[ "$(git -C "$TEST_ROOT/archive.git" rev-parse HEAD)" = "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" ]
}

@test "Ctrl+C stops the agent plugins of a shared sync" {
	mkdir -p "$SHARED/claude"
	archive_table requires 'claude = ""'
	# shellcheck disable=SC2016 # engramma.toml expands it
	archive_links 'claude/settings.json ${CLAUDE_HOME}/settings.json'
	echo '{"enabledPlugins": {"one@team": true, "two@team": true, "three@team": true}}' >"$SHARED/claude/settings.json"
	cat >"$TEST_ROOT/bin/claude" <<'EOF'
#!/bin/sh
case "$*" in
	*--json) echo '[]' ;;
	"plugin install"*) echo "$*" >>"$TEST_ROOT/claude.log"; touch "$TEST_ROOT/downloading"; sleep 15 ;;
esac
EOF
	chmod +x "$TEST_ROOT/bin/claude"
	PATH="$TEST_ROOT/bin:$PATH" interrupt_download INT sync shared --yes
	[ "$status" -eq 130 ]
	[ "$(wc -l <"$TEST_ROOT/claude.log")" -eq 1 ]
	[[ "$output" == *"interrupted"* ]]
	[ ! -e "$FAKE_MISE_LOG" ]
}

@test "Ctrl+C stops the check of SSH access before a sync" {
	register_repo "gamma" "git@example.test:team/gamma.git"
	printf '#!/bin/sh\ntouch "$TEST_ROOT/downloading"\nexec sleep 14\n' >"$TEST_ROOT/bin/ssh"
	chmod +x "$TEST_ROOT/bin/ssh"
	PATH="$TEST_ROOT/bin:$PATH" interrupt_download INT sync demo --yes
	[ "$status" -eq 130 ]
}

@test "the dashboard counts missing programs on their row and suggests saving first" {
	mkdir -p "$ENGRAMMA_DIR/workspaces/broken"
	printf '[repos]\n"../x" = "https://example.com/x.git"\n' >"$ENGRAMMA_DIR/workspaces/broken/workspace.toml"
	echo "new note" >>"$NOTES/docs/guide.md"
	run_in_terminal 140 '' 'stty rows 40; { sleep 2; printf "\033[D/Shared fil"; sleep 1; printf "\033"; sleep 0.3; printf "/demo"; sleep 1; printf "\033"; sleep 0.3; printf "\033"; } | timeout 20 script -qec "stty rows 40 cols 140; \"$SYNC\" --color never app" /dev/null'
	[[ "$output" == *"Shared files"*"1 program to install"*"Sync · 1 program to install"* ]]
	[[ "$output" == *"Archive actions · "*"to save"* ]]
}
