#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	ARCHIVE_CONFIG="$XDG_CONFIG_HOME/engramma/archive"
	SOURCE="$ENGRAMMA_DIR"
	unset ENGRAMMA_DIR ENGRAMMA_VERBOSE
	mkdir -p "$HOME/.local/bin"
	printf '#!/bin/sh\nexit 0\n' >"$HOME/.local/bin/claude"
	chmod +x "$HOME/.local/bin/claude"
	git -C "$SOURCE" init -q
	git -C "$SOURCE" add -A
	git -C "$SOURCE" commit -qm 'Test archive'
	git clone -q --bare "$SOURCE" "$TEST_ROOT/archive.git"
	git -C "$SOURCE" remote add origin "$TEST_ROOT/archive.git"
	git -C "$SOURCE" push -qu origin main
}

teardown() {
	teardown_sandbox
}

@test "first setup in a terminal opens the wizard and q leaves the workstation untouched" {
	run_in_terminal 110 'q\n' '"$SYNC" setup --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Engramma guided setup"*"Setup cancelled"* ]]
	[ ! -e "$ARCHIVE_CONFIG" ]
	[ ! -e "$HOME/engramma-data" ]
	[ ! -L "$HOME/.local/bin/eng" ]
	[ ! -d "$XDG_STATE_HOME/engramma" ]
}

@test "first wizard setup creates an archive with Claude and defaults memory to off" {
	run_in_terminal 110 '\n\nclaude\n\n\ny\n' '"$SYNC" setup --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"1. Archive"*"2. Agents"*"3. Claude memory"*"4. Session start"*"6. Preview"*"Review the destination"* ]]
	[[ "$output" == *"Claude memory: off"*"Session start: check"* ]]
	grep -q "engramma session-start" "$ENGRAMMA_CLAUDE_HOME/settings.json"
	[ "$("$SYNC" config get session_start)" = check ]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$HOME/engramma-data" ]
	[ -L "$HOME/.local/bin/eng" ]
	[ -L "$ENGRAMMA_CLAUDE_HOME/CLAUDE.md" ]
	run "$SYNC" agents
	[[ "$output" == *"claude   active"* && "$output" == *"sync disabled"* ]]
}

@test "the wizard can go back and change agent choice before cancelling at review" {
	run_in_terminal 110 '\n\nclaude\nb\nnone\ne\nnone\nn\n' '"$SYNC" setup --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"3. Claude memory"*"2. Agents"*"Agents: none"*"6. Preview"*"Setup cancelled"* ]]
	[ ! -e "$ARCHIVE_CONFIG" ]
	[ ! -e "$HOME/engramma-data" ]
	[ ! -L "$HOME/.local/bin/eng" ]
}

@test "the wizard accepts spaces between agent names and explains a rejected answer" {
	run_in_terminal 110 '\n\nclaude, cursor\n claude , codex \nn\n\nn\n' '"$SYNC" setup --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"'claude,cursor' is not valid: write claude, codex or copilot once each"* ]]
	[[ "$output" == *"Agents: claude,codex"* ]]
	[ ! -e "$ARCHIVE_CONFIG" ]
}

@test "wizard preview on an existing local archive writes neither settings nor logs" {
	run_in_terminal 110 "2\n$SOURCE\nnone\nn\n" '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"6. Preview"*"dry run finished"*"Setup cancelled"* ]]
	[ ! -e "$ARCHIVE_CONFIG" ]
	[ ! -d "$XDG_STATE_HOME/engramma" ]
	[ ! -e "$XDG_CONFIG_HOME/engramma/agent-profiles" ]
	[ ! -L "$HOME/.local/bin/eng" ]
}

@test "the guided dry run stops at review and does not clone the remote" {
	run_in_terminal 110 "3\nfile://$TEST_ROOT/archive.git\n\nnone\n" '"$SYNC" setup --wizard -n --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"6. Preview"*"would clone"* ]]
	[[ "$output" != *"Apply the setup?"* ]]
	[ ! -e "$ARCHIVE_CONFIG" ]
	[ ! -e "$HOME/engramma-data" ]
}

@test "the wizard clones a remote to a path with spaces and syncs the chosen workspace" {
	run_in_terminal 110 "3\nfile://$TEST_ROOT/archive.git\n$HOME/my data\nnone\ny\ndemo\ny\n" '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"archive cloned"*"7. First workspace"* ]]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$HOME/my data" ]
	[ -d "$WORKSPACE/alpha/.git" ]
}

@test "an archive created through init is guided every time and keeps the previous choices" {
	"$SYNC" init >/dev/null
	run_in_terminal 110 '\nnone\ny\n\n' '"$SYNC" setup --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Selected archive: ~/engramma-data"* ]]
	run_in_terminal 110 '\n\nq\n' '"$SYNC" setup --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Engramma guided setup"*"Agents [none, b back, q cancel]"* ]]
	run_in_terminal 110 'q\n' '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Engramma guided setup"*"Setup cancelled"* ]]
}

@test "direct setup flags and noninteractive mode do not start the wizard" {
	run_in_terminal 110 '' '"$SYNC" setup --non-interactive --plain'
	[ "$status" -eq 1 ]
	[[ "$output" != *"Engramma guided setup"* ]]
	run "$SYNC" setup --wizard --non-interactive
	[ "$status" -eq 2 ]
	[[ "$output" == *"needs an interactive terminal"* ]]
	run_in_terminal 110 'n\n' '"$SYNC" setup --agents none --plain'
	[ "$status" -eq 0 ]
	[[ "$output" != *"Engramma guided setup"* && "$output" == *"Apply the setup? [y/N]"* ]]
}

@test "the wizard asks again for a path that is not absolute" {
	run_in_terminal 110 "3\nfile://$TEST_ROOT/archive.git\n:~/data\n3\nfile://$TEST_ROOT/archive.git\n$HOME/data\nnone\nn\n" '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Write a full path: one starting with / or with ~/."* ]]
	[[ "$output" == *"Archive: ~/data"* ]]
	[ ! -e "$PWD/:~" ]
}

@test "the wizard distinguishes the setup preview from approved SSH changes" {
	run_in_terminal 110 "2\n$SOURCE\nnone\nn\n" '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"setup shown above has not been applied."*"Apply the setup?"* ]]
}

@test "the wizard asks which integrations of the archive stay active on this computer" {
	MANIFEST="$SOURCE/engramma.toml" archive_table integrations 'boost = {}' 'tool = { hooks = "tool-agent-state" }'
	run_in_terminal 110 "2\n$SOURCE\nnone\nmade-up\nboost\ny\n" '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"5. Integrations"*"In the archive: boost tool"* ]]
	[[ "$output" == *"Choose from boost tool, all or none."* ]]
	[[ "$output" == *"Integrations: boost"*"selection saved for this computer: boost"* ]]
	[ "$(cat "$XDG_CONFIG_HOME"/engramma/integration-profiles/*)" = boost ]
}

@test "the wizard accepts spaces between integration names" {
	MANIFEST="$SOURCE/engramma.toml" archive_table integrations 'boost = {}' 'tool = { hooks = "tool-agent-state" }'
	run_in_terminal 110 "2\n$SOURCE\nnone\n boost , tool \ny\n" '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[[ "$output" != *"Choose from boost tool, all or none."* ]]
	[[ "$output" == *"Integrations: boost,tool"* ]]
	[ "$(cat "$XDG_CONFIG_HOME"/engramma/integration-profiles/*)" = boost,tool ]
}

@test "symbol selection previews real icons and cancelling leaves configuration untouched" {
	run_in_terminal 100 '7\n3\nq\n' 'env -u ENGRAMMA_ICONS "$SYNC" setup --wizard'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Choose 1, 2 or 3."*"o Using ascii symbols."*"Setup cancelled."* ]]
	[ ! -e "$XDG_CONFIG_HOME/engramma/config.toml" ]
}

@test "applying guided setup remembers the symbol choice alongside existing settings" {
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	printf 'threads = 2\n' >"$XDG_CONFIG_HOME/engramma/config.toml"
	run_in_terminal 100 '3\n\n\nnone\ny\n' 'env -u ENGRAMMA_ICONS "$SYNC" setup --wizard'
	[ "$status" -eq 0 ]
	[[ "$output" == *"o Using ascii symbols."* ]]
	run "$SYNC" config
	[[ "$output" == *"threads"*"2"* && "$output" == *"icons"*"ascii"* ]]
}

@test "keyboard agent selection filters and toggles an agent before preview" {
	run_in_terminal 100 '\n\n\n?\n/claude \n\n\n' 'timeout 12 "$SYNC" setup --wizard --dry-run'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Agents: claude"* && "$output" == *"Claude memory: off"* ]]
	[ ! -e "$ARCHIVE_CONFIG" ]
}

@test "the keyboard picker leaves no Python bytecode in the program directory" {
	local program="$TEST_ROOT/program"
	mkdir -p "$program/bin"
	cp "$SYNC" "$program/bin/eng"
	export PICKER_PROGRAM="$program/bin/eng"
	run_in_terminal 100 '\n\n\n?\n/claude \n\n\n' 'timeout 12 "$PICKER_PROGRAM" setup --wizard --dry-run'
	[ "$status" -eq 0 ]
	[ -z "$(find "$program" -name __pycache__)" ]
}

@test "a new archive in the wizard proposes default_agents of eng config" {
	mkdir -p "$XDG_CONFIG_HOME/engramma"
	echo 'default_agents = "codex"' >"$XDG_CONFIG_HOME/engramma/config.toml"
	run_in_terminal 110 '\n\n\nn\n' '"$SYNC" setup --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Agents [codex"* && "$output" == *"Agents: codex"* ]]
}

@test "the wizard shows the Git identity of the archive, or the commands that set it" {
	run_in_terminal 110 '\n\nq\n' '"$SYNC" setup --plain'
	[[ "$output" == *"Git identity: Test <test@example.com>"* ]]
	printf '[init]\n\tdefaultBranch = main\n' >"$GIT_CONFIG_GLOBAL"
	# A repository-local identity where setup starts is not the archive identity.
	export TEST_ROOT
	git init -q "$TEST_ROOT/project"
	git -C "$TEST_ROOT/project" config user.name Project
	git -C "$TEST_ROOT/project" config user.email project@example.com
	run_in_terminal 110 '\n\nq\n' 'cd "$TEST_ROOT/project" && "$SYNC" setup --plain'
	[[ "$output" == *"Git identity missing"*'git config --global user.name "Your Name"'*"git config --global user.email you@example.com"* ]]
}

@test "the wizard preview does not prepare SSH or reach the archive" {
	run_in_terminal 110 "3\ngit@github.invalid:account/archive.git\nq\n" '"$SYNC" setup --wizard --dry-run --plain'
	[[ "$output" != *"No SSH key"* && "$output" != *"Checking access"* ]]
}

@test "an ssh:// address with a port gets the same SSH preparation" {
	export HOME="$TEST_ROOT/no-key-home"
	mkdir -p "$HOME"
	run_in_terminal 110 "3\nssh://git@github.invalid:2222/account/archive.git\nn\nq\n" 'SSH_AUTH_SOCK= "$SYNC" setup --wizard --plain'
	[[ "$output" == *"No SSH key in ~/.ssh"* && "$output" == *"Cannot read the archive"* ]]
}

@test "the wizard checks that the archive answers before cloning it, and can go back" {
	run_in_terminal 110 "3\nfile://$TEST_ROOT/missing.git\nb\nq\n" '"$SYNC" setup --wizard --plain'
	[[ "$output" == *"Cannot read the archive"*"[r check again, b back, c continue anyway, q cancel]"* ]]
	[ ! -e "$ARCHIVE_CONFIG" ]
	run_in_terminal 110 "3\nfile://$TEST_ROOT/archive.git\nq\n" '"$SYNC" setup --wizard --plain'
	[[ "$output" == *"The archive answers."* ]]
}

@test "before an SSH clone the wizard offers to create a key and shows where to register it" {
	export HOME="$TEST_ROOT/no-key-home"
	mkdir -p "$HOME"
	run_in_terminal 110 "3\ngit@github.invalid:account/archive.git\nn\nq\n" 'SSH_AUTH_SOCK= "$SYNC" setup --wizard --plain'
	[[ "$output" == *"No SSH key in ~/.ssh"*"Create one now with ssh-keygen -t ed25519?"* ]]
	[[ "$output" == *"Cannot read the archive"* ]]
	[ ! -e "$HOME/.ssh/id_ed25519" ]
}

@test "the wizard ends with the next steps" {
	run_in_terminal 110 '\n\nclaude\n\n\ny\n' '"$SYNC" setup --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Next steps"*"eng check"* ]]
}

@test "a host never seen by SSH is trusted only after its fingerprints are confirmed" {
	export HOME="$TEST_ROOT/known-home"
	mkdir -p "$HOME/.ssh" "$TEST_ROOT/fake"
	ssh-keygen -q -t ed25519 -N "" -f "$HOME/.ssh/id_ed25519"
	ssh-keygen -q -t ed25519 -N "" -f "$TEST_ROOT/hostkey"
	printf '#!/bin/sh\necho "github.invalid $(cat "%s/hostkey.pub" | cut -d" " -f1-2)"\n' "$TEST_ROOT" >"$TEST_ROOT/fake/ssh-keyscan"
	chmod +x "$TEST_ROOT/fake/ssh-keyscan"
	export PATH="$TEST_ROOT/fake:$PATH"
	local fingerprint
	fingerprint="$(ssh-keygen -lf "$TEST_ROOT/hostkey.pub" | awk '{ print $2 }')"
	# An agent that already holds the key: the wizard asks only about the host.
	eval "$(ssh-agent -s)" >/dev/null
	ssh-add -q "$HOME/.ssh/id_ed25519"

	run_in_terminal 110 "3\ngit@github.invalid:account/archive.git\nn\nq\n" '"$SYNC" setup --wizard --plain'
	[[ "$output" == *"SSH has never connected to github.invalid"*"$fingerprint"* ]]
	[ ! -e "$HOME/.ssh/known_hosts" ]

	run_in_terminal 110 "3\ngit@github.invalid:account/archive.git\ny\nq\n" '"$SYNC" setup --wizard --plain'
	kill "$SSH_AGENT_PID"
	[[ "$output" == *"github.invalid added to ~/.ssh/known_hosts"* ]]
	[[ "$output" == *"SSH changes you approve now take effect immediately"*"Trust github.invalid"* ]]
	[[ "$output" != *"othing has been changed yet"* ]]
	ssh-keygen -F github.invalid -f "$HOME/.ssh/known_hosts" >/dev/null
}

# Another computer sends a commit that this one has not received.
publish_commit() {
	git clone -q "$TEST_ROOT/archive.git" "$TEST_ROOT/publisher"
	mkdir -p "$TEST_ROOT/publisher/shared"
	echo new >"$TEST_ROOT/publisher/shared/published.md"
	# shellcheck disable=SC2016 # expanded by Engramma
	MANIFEST="$TEST_ROOT/publisher/engramma.toml" add_link published.md '${HOME}/published.md'
	git -C "$TEST_ROOT/publisher" add .
	git -C "$TEST_ROOT/publisher" commit -qm "Publish a shared file"
	git -C "$TEST_ROOT/publisher" push -q
}

nothing_saved() {
	[ -f "$SOURCE/shared/published.md" ] && [ ! -e "$HOME/published.md" ] && [ ! -e "$ARCHIVE_CONFIG" ] &&
		[ ! -e "$XDG_CONFIG_HOME/engramma/agent-profiles" ] && [ ! -L "$HOME/.local/bin/eng" ]
}

@test "setup asks again and saves no choice when receiving changes the approved plan" {
	publish_commit
	run_in_terminal 110 'y\nn\n' "timeout 15 \"\$SYNC\" setup '$SOURCE' --agents none --plain"
	[[ "$output" == *"Apply the setup? [y/N]"*"The archive changed after the plan"*"published.md"*"Apply the setup? [y/N]"*"Nothing changed"* ]]
	nothing_saved
	run_in_terminal 110 'y\n' "timeout 15 \"\$SYNC\" setup '$SOURCE' --agents none --plain"
	[ "$(cat "$ARCHIVE_CONFIG")" = "$SOURCE" ]
	[ -L "$HOME/published.md" ]
	[ -n "$(ls "$XDG_CONFIG_HOME/engramma/agent-profiles")" ]
}

@test "the guided setup shows a new plan when receiving changes the approved one" {
	publish_commit
	run_in_terminal 110 "2\n$SOURCE\nnone\ny\nn\n" 'timeout 15 "$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"The archive changed after the plan"*"6. Preview"*"published.md"*"Setup cancelled"* ]]
	nothing_saved
}

# No choice, command or archive of an unfinished setup is left on the computer.
nothing_installed() {
	[ ! -e "$ARCHIVE_CONFIG" ] && [ ! -e "$HOME/engramma-data" ] && [ ! -L "$HOME/.local/bin/eng" ] &&
		[ ! -d "$XDG_STATE_HOME/engramma" ] && [ -z "$(find "$HOME" -name '.engramma-*')" ]
}

@test "Ctrl+C at a question of the guided setup changes nothing" {
	type_in_terminal '"$SYNC" setup --plain' "$(shown 'Choice [1')" '\003'
	[ "$status" -eq 130 ]
	nothing_installed
	type_in_terminal '"$SYNC" setup --plain' true '\n\nclaude\n\n\n' "$(shown 'Apply the setup?')" '\003'
	[ "$status" -eq 130 ]
	nothing_installed
}

@test "empty and unknown answers never apply the guided setup" {
	run_in_terminal 110 "2\n\n3\n\n9\n\n\nnone\nmaybe\n\n" '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Enter the archive directory."*"Enter a Git address"*"Choose one of the menu items."* ]]
	[[ "$output" == *"Answer y, e or n."*"Setup cancelled."* ]]
	nothing_installed
	# The end of the input cancels too.
	run_in_terminal 110 '\n\nnone\n' '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Apply the setup?"*"Setup cancelled."* ]]
	nothing_installed
}

@test "Esc closes a list of the guided setup and asks the same question again" {
	MANIFEST="$SOURCE/engramma.toml" archive_table integrations 'boost = {}'
	type_in_terminal 'env ENGRAMMA_ICONS=ascii "$SYNC" setup --wizard' \
		"$(shown 'Choice [1')" '?\n' "$(shown 'Setup › Archive')" '\033' \
		"$(shown 'Choice [1' 2)" "2\n$SOURCE\n" \
		"$(shown 'Agents [')" '?\n' "$(shown 'Setup › Agents')" '\033' \
		"$(shown 'Agents [' 2)" 'none\n' \
		"$(shown 'Integrations [')" '?\n' "$(shown 'Setup › Integrations')" '\033' \
		"$(shown 'Integrations [' 2)" 'q\n'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Setup cancelled."* ]]
	nothing_installed
}

@test "a clone that fails halfway leaves nothing and the same answers work later" {
	local real answers="3\nfile://$TEST_ROOT/archive.git\n\nnone\ny\n\n"
	real="$(command -v git)"
	mkdir "$TEST_ROOT/bin"
	printf '#!/bin/bash\nif [ "$1" = clone ]; then mkdir -p "${!#}/workspaces"; exit 128; fi\nexec %s "$@"\n' "$real" >"$TEST_ROOT/bin/git"
	chmod +x "$TEST_ROOT/bin/git"
	PATH="$TEST_ROOT/bin:$PATH" run_in_terminal 110 "$answers" '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 1 ]
	[[ "$output" == *"clone of file://$TEST_ROOT/archive.git failed"* ]]
	nothing_installed

	run_in_terminal 110 "$answers" '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$HOME/engramma-data" ]
	[ -L "$HOME/.local/bin/eng" ]
}

@test "an archive that cannot be created leaves nothing and can be created later" {
	local answers="1\n$HOME/closed/data\nnone\ny\n"
	mkdir "$HOME/closed"
	chmod a-w "$HOME/closed"
	run_in_terminal 110 "$answers" '"$SYNC" setup --wizard --plain'
	chmod u+w "$HOME/closed"
	[ "$status" -eq 1 ]
	[[ "$output" == *"cannot prepare the archive"* ]]
	nothing_installed
	[ -z "$(ls -A "$HOME/closed")" ]

	run_in_terminal 110 "$answers" '"$SYNC" setup --wizard --plain'
	[ "$status" -eq 0 ]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$HOME/closed/data" ]
}

@test "a guided setup that cannot write one link keeps the archive and is completed by a retry" {
	chmod a-w "$HOME/.local/bin"
	run_in_terminal 110 "2\n$SOURCE\nnone\ny\n\n" '"$SYNC" setup --wizard --plain'
	chmod u+w "$HOME/.local/bin"
	[ "$status" -eq 1 ]
	[[ "$output" == *"archive linked, configuration to complete"* ]]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$SOURCE" ]
	[ ! -L "$HOME/.local/bin/eng" ]

	run_in_terminal 110 '\n\ny\n\n' '"$SYNC" setup --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Selected archive:"*"Agents: none"* ]]
	[ -L "$HOME/.local/bin/eng" ]
}

@test "Ctrl+C during the clone leaves nothing and the same answers work later" {
	local real answers="3\nfile://$TEST_ROOT/archive.git\n\nnone\ny\n" command
	real="$(command -v git)"
	mkdir "$TEST_ROOT/bin"
	printf '#!/bin/bash\nif [ "$1" = clone ]; then mkdir -p "${!#}/workspaces"; touch "%s/cloning"; sleep 5; fi\nexec %s "$@"\n' "$TEST_ROOT" "$real" >"$TEST_ROOT/bin/git"
	chmod +x "$TEST_ROOT/bin/git"
	for command in '"$SYNC" setup --wizard --plain' "\"\$SYNC\" setup file://$TEST_ROOT/archive.git --agents none --plain"; do
		rm -f "$TEST_ROOT/cloning"
		[[ "$command" == *--wizard* ]] || answers='y\n'
		PATH="$TEST_ROOT/bin:$PATH" type_in_terminal "$command" true "$answers" '[ -e "$TEST_ROOT/cloning" ]' '\003'
		[ "$status" -eq 130 ]
		nothing_installed
	done

	run "$SYNC" setup "file://$TEST_ROOT/archive.git" --agents none --yes
	[ "$status" -eq 0 ]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$HOME/engramma-data" ]
}

@test "Ctrl+C at the last question of the guided setup ends it and keeps the finished setup" {
	type_in_terminal '"$SYNC" setup --wizard --plain' true "2\n$SOURCE\nnone\ny\n" "$(shown 'Workspace to sync')" '\003'
	[ "$status" -eq 130 ]
	[[ "$output" != *"Next steps"* ]]
	[ "$(cat "$ARCHIVE_CONFIG")" = "$SOURCE" ]
	[ -L "$HOME/.local/bin/eng" ]
	[ ! -e "$WORKSPACE" ]
}

@test "Ctrl+C is not lost while the setup waits for the archive" {
	exec 8<"$SOURCE"
	flock 8
	# The other process ends while the setup still waits for it.
	(sleep 4.5 && flock -u 8) &
	type_in_terminal '"$SYNC" setup --wizard --plain 8<&-' true "2\n$SOURCE\nnone\ny\n" 'sleep 2.5' '\003'
	exec 8<&-
	[ "$status" -eq 130 ]
	[ ! -L "$HOME/.local/bin/eng" ]
}

@test "a menu of the guided setup hands Ctrl+C back to it" {
	local real
	real="$(command -v git)"
	mkdir "$TEST_ROOT/bin"
	printf '#!/bin/bash\nif [ "$1" = clone ]; then mkdir -p "${!#}/workspaces"; touch "%s/cloning"; sleep 5; fi\nexec %s "$@"\n' "$TEST_ROOT" "$real" >"$TEST_ROOT/bin/git"
	chmod +x "$TEST_ROOT/bin/git"
	PATH="$TEST_ROOT/bin:$PATH" type_in_terminal 'env -u ENGRAMMA_DIR "$SYNC" setup --wizard' "$(shown 'Symbols [')" '\n' "$(shown 'Choice [')" '?\n' "$(shown 'Move')" '\033[B\033[B\n' \
		"$(shown 'Git address')" "file://$TEST_ROOT/archive.git\n\nnone\ny\n" '[ -e "$TEST_ROOT/cloning" ]' '\003'
	[ "$status" -eq 130 ]
	nothing_installed
}

@test "Ctrl+C while the archive access is checked ends the guided setup" {
	mkdir "$TEST_ROOT/bin"
	printf '#!/bin/bash\ntouch "%s/checking"\nsleep 8\nexit 1\n' "$TEST_ROOT" >"$TEST_ROOT/bin/timeout"
	chmod +x "$TEST_ROOT/bin/timeout"
	SECONDS=0
	PATH="$TEST_ROOT/bin:$PATH" type_in_terminal '"$SYNC" setup --wizard --plain' true "3\nfile://$TEST_ROOT/archive.git\n" '[ -e "$TEST_ROOT/checking" ]' '\003'
	[ "$status" -eq 130 ]
	[ "$SECONDS" -lt 7 ]
	nothing_installed
}

@test "Ctrl+C in the guided setup ends the SSH agent it started" {
	# Engramma prefers the agent of the desktop session, which has no setting to turn it off.
	[ ! -S "/run/user/$(id -u)/gcr/ssh" ] || skip "this session has its own SSH agent"
	mkdir -p "$HOME/.ssh" "$TEST_ROOT/agents" "$TEST_ROOT/bin"
	ssh-keygen -q -t ed25519 -N "" -f "$HOME/.ssh/id_ed25519"
	# ssh-add ignores HOME: a stand-in keeps the real keys out of the test.
	printf '#!/bin/sh\n[ "$1" != -l ] || exit 2\ntouch "%s/key-added"\n' "$TEST_ROOT" >"$TEST_ROOT/bin/ssh-add"
	chmod +x "$TEST_ROOT/bin/ssh-add"
	export PATH="$TEST_ROOT/bin:$PATH" AGENTS="$TEST_ROOT/agents"
	type_in_terminal 'env SSH_AUTH_SOCK= TMPDIR="$AGENTS" "$SYNC" setup --wizard --plain' \
		true '3\ngit@github.invalid:account/archive.git\ny\n' "$(shown '[r check again')" '\003'
	# An agent left behind must not outlive the test.
	refute pkill -f "ssh-agent -D -a $AGENTS"
	[ "$status" -eq 130 ]
	[ -e "$TEST_ROOT/key-added" ]
	[ -z "$(ls -A "$AGENTS")" ]
}
