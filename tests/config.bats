#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	CONFIG="$XDG_CONFIG_HOME/engramma/config.toml"
	mkdir -p "$(dirname "$CONFIG")"
}

teardown() {
	teardown_sandbox
}

@test "config lists every setting with its default and what it does" {
	run "$SYNC" config
	[ "$status" -eq 0 ]
	[[ "$output" == *"~/.config/engramma/config.toml"* ]]
	[[ "$output" == *"threads"*"3"*"default"*"repos cloned or updated at the same time"* ]]
	[[ "$output" == *"parallel"*"true"*"default"* ]]
	[[ "$output" == *"icons"*"auto"*"default"* ]]
	[[ "$output" == *"theme"*"auto"*"default"* ]]
	[[ "$output" == *"workspaces_root"*"~/workspace"*"default"* ]]
	[[ "$output" == *"logs_keep"*"20"*"default"* ]]
}

@test "config shows values from the file and the variables that override it" {
	printf 'threads = 5  # more at once\ntheme = "basic"\nicons = "ascii"\n' >"$CONFIG"
	run env ENGRAMMA_ICONS=nerd "$SYNC" config
	[ "$status" -eq 0 ]
	[[ "$output" == *"threads"*"5"*"this computer"* ]]
	[[ "$output" == *"theme"*"basic"*"this computer"* ]]
	[[ "$output" == *"icons"*"nerd"*"ENGRAMMA_ICONS"* ]]
}

@test "config preserves workspace root paths with spaces and comments" {
	printf 'workspaces_root = "~/Project Files"  # keep this comment\n' >"$CONFIG"
	run "$SYNC" config get workspaces_root
	[ "$status" -eq 0 ]
	[ "$output" = "~/Project Files" ]
	run "$SYNC" config set workspaces_root "$HOME/Other Projects"
	[ "$status" -eq 0 ]
	[ "$(tr -s ' ' <"$CONFIG")" = "workspaces_root = \"$HOME/Other Projects\" # keep this comment" ]
	run "$SYNC" config get workspaces_root
	[ "$output" = "$HOME/Other Projects" ]
	run "$SYNC" list demo --json
	[[ "$output" == *"$HOME/Other Projects/demo"* ]]
}

@test "config all reports the selected archive and current workstation without writing" {
	local selected="$TEST_ROOT/selected archive"
	mkdir -p "$selected/workspaces/one" "$selected/shared"
	git init -q "$selected"
	printf 'format = 1\n[agents]\ndefault = ["codex"]\n[integrations]\nboost = {}\nrepomix = {}\n' >"$selected/engramma.toml"
	printf 'one %s\ndemo %s\n' "$HOME/one" "$HOME/unrelated" >"$(dirname "$CONFIG")/paths"
	run "$SYNC" --data-dir "$selected" config --all
	[ "$status" -eq 0 ]
	[[ "$output" == *"$selected"*"agents        codex"*"Claude memory off"*"integrations  boost, repomix"* ]]
	[[ "$output" == *"one  ~/one"* ]]
	[[ "$output" != *"unrelated"* ]]
	[ ! -e "$CONFIG" ]
	[ ! -e "$(dirname "$CONFIG")/archive" ]
}

@test "config all retains the settings table before an archive is selected" {
	run env -u ENGRAMMA_DIR -u ENGRAMMA_DATA_DIR "$SYNC" config --all
	[ "$status" -eq 0 ]
	[[ "$output" == *"Archive not configured"*"threads"*"default"* ]]
	[ ! -e "$CONFIG" ]
}

@test "invalid values and unknown keys fall back to the default and are reported" {
	printf 'threads = "many"\nlog_keep = 5\n' >"$CONFIG"
	run "$SYNC" config
	[[ "$output" == *"threads"*"3"*"default"* ]]
	[[ "$output" == *"threads = \"many\" in ~/.config/engramma/config.toml is not valid (expected a number from 1): using 3"* ]]
	[[ "$output" == *"unknown key 'log_keep'"* ]]
	run "$SYNC" check
	[[ "$output" == *"configuration: threads = \"many\" in"* ]]
	[[ "$output" == *"configuration: unknown key 'log_keep'"* ]]
}

@test "config rejects unknown actions, keys, values and options" {
	run "$SYNC" config demo
	[ "$status" -eq 2 ]
	run "$SYNC" config -v
	[ "$status" -eq 2 ]
	run "$SYNC" config get log_keep
	[ "$status" -eq 2 ]
	[[ "$output" == *"Unknown setting: log_keep"* ]]
	run "$SYNC" config set threads many
	[ "$status" -eq 2 ]
	[[ "$output" == *"Invalid value for threads: 'many' (expected a number from 1)"* ]]
	run "$SYNC" config set threads
	[ "$status" -eq 2 ]
	[ ! -e "$CONFIG" ]
}

@test "config set writes a commented file, keeps comments and unset restores the default" {
	rm -rf "$(dirname "$CONFIG")"
	run "$SYNC" config set threads 6
	[ "$status" -eq 0 ]
	[[ "$output" == *"threads = 6 in ~/.config/engramma/config.toml"* ]]
	grep -qE '^threads = 6 +# repos cloned or updated at the same time' "$CONFIG"
	grep -qE '^# parallel = true +# false updates one repo at a time' "$CONFIG"
	[ "$("$SYNC" config get threads)" = 6 ]

	printf 'logs_keep = 5  # mine\n' >>"$CONFIG"
	"$SYNC" config set logs_keep 9 >/dev/null
	[ "$(grep -c '^logs_keep' "$CONFIG")" -eq 1 ]
	grep -qE '^logs_keep = 9 +# mine$' "$CONFIG"

	run "$SYNC" config unset threads
	[ "$status" -eq 0 ]
	[[ "$output" == *"threads removed from ~/.config/engramma/config.toml: default 3"* ]]
	grep -qE '^# threads = 3 +# repos cloned' "$CONFIG"
	[ "$("$SYNC" config get threads)" = 3 ]
	[ "$("$SYNC" config path)" = "$CONFIG" ]
}

@test "every setting has an ENGRAMMA_ variable, and set says when one overrides the file" {
	run env ENGRAMMA_THREADS=2 ENGRAMMA_LOGS_KEEP=4 "$SYNC" config
	[[ "$output" == *"threads"*"2"*"ENGRAMMA_THREADS"* ]]
	[[ "$output" == *"logs_keep"*"4"*"ENGRAMMA_LOGS_KEEP"* ]]
	run env ENGRAMMA_THREADS=2 "$SYNC" config set threads 6
	[[ "$output" == *"ENGRAMMA_THREADS=2 in this shell still overrides it"* ]]
	run env ENGRAMMA_PARALLEL=sometimes "$SYNC" config
	[[ "$output" == *"ENGRAMMA_PARALLEL=sometimes is not valid (expected true or false)"* ]]
}

@test "config edit opens the editor and reports the lines that are not valid" {
	printf '#!/bin/sh\necho "threads = \\"lots\\"" >>"$1"\n' >"$TEST_ROOT/editor"
	chmod +x "$TEST_ROOT/editor"
	run env VISUAL="$TEST_ROOT/editor" "$SYNC" config edit
	[ "$status" -eq 1 ]
	[[ "$output" == *"threads = \"lots\" in"* ]]
	grep -q '^# logs_keep = 20' "$CONFIG"

	printf '#!/bin/sh\nexit 0\n' >"$TEST_ROOT/editor"
	sed -i '/^threads = .lots/d' "$CONFIG"
	run env VISUAL="$TEST_ROOT/editor --wait" "$SYNC" config edit
	[ "$status" -eq 0 ]
	[[ "$output" == *"settings checked"* ]]
}

@test "setup writes the commented settings file once, and never over an existing one" {
	rm -rf "$(dirname "$CONFIG")"
	run "$SYNC" setup --yes
	[[ "$output" == *"settings file with every key commented"* ]]
	grep -q '^# threads = 3' "$CONFIG"
	echo "threads = 2" >"$CONFIG"
	run "$SYNC" setup --yes
	[[ "$output" != *"settings file with every key commented"* ]]
	[ "$(cat "$CONFIG")" = "threads = 2" ]
}

@test "workspaces_root chooses where workspace directories are created" {
	printf 'workspaces_root = "~/dev"\n' >"$CONFIG"
	"$SYNC" sync --yes demo >/dev/null
	[ -d "$HOME/dev/demo/alpha/.git" ]
	[ ! -e "$HOME/workspace/demo" ]
	run "$SYNC" new other ../outside
	[ "$status" -eq 2 ]
	[[ "$output" == *"relative to ~/dev"* ]]
}

@test "logs_keep limits the logs kept" {
	printf 'logs_keep = 2\n' >"$CONFIG"
	"$SYNC" check >/dev/null || true
	"$SYNC" check >/dev/null || true
	"$SYNC" check >/dev/null || true
	[ "$(find "$XDG_STATE_HOME/engramma/logs" -name '*.log' | wc -l)" -eq 2 ]
}

@test "config set keeps backslashes in a value and a comment written without a space" {
	run "$SYNC" config set workspaces_root '/tmp/new\notes'
	[ "$status" -eq 0 ]
	[ "$("$SYNC" config get workspaces_root)" = '/tmp/new\notes' ]
	[ "$(grep -c '^workspaces_root' "$CONFIG")" -eq 1 ]
	sed -i '/threads/d' "$CONFIG"
	printf 'threads = 4#keep this\n' >>"$CONFIG"
	"$SYNC" config set threads 5 >/dev/null
	grep -qE '^threads = 5 +#keep this$' "$CONFIG"
	"$SYNC" config unset threads >/dev/null
	grep -qE '^# threads = 3 +#keep this$' "$CONFIG"
}

@test "the commented settings file never replaces a file written meanwhile" {
	echo "threads = 2" >"$CONFIG"
	VISUAL=/bin/true run "$SYNC" config edit
	[ "$status" -eq 0 ]
	[ "$(cat "$CONFIG")" = "threads = 2" ]
	[ -z "$(find "$(dirname "$CONFIG")" -name 'config.toml?*')" ]
}

@test "color follows --color, then the variables, then the setting" {
	unset NO_COLOR
	run "$SYNC" config
	[[ "$output" != *$'\e['* ]]
	run "$SYNC" --color always config
	[[ "$output" == *$'\e['* ]]
	run env NO_COLOR=1 "$SYNC" config --color=always
	[[ "$output" == *$'\e['* ]]
	run env FORCE_COLOR=1 "$SYNC" config
	[[ "$output" == *$'\e['* ]]
	run env FORCE_COLOR=1 NO_COLOR=1 "$SYNC" config --color never
	[[ "$output" != *$'\e['* ]]
	echo 'color = "always"' >"$CONFIG"
	run "$SYNC" config
	[[ "$output" == *$'\e['* ]]
	run env NO_COLOR=1 "$SYNC" config
	[[ "$output" != *$'\e['* ]]
	run "$SYNC" config --color sometimes
	[ "$status" -eq 2 ]
	run "$SYNC" config --color
	[ "$status" -eq 2 ]
}

@test "density detailed shows every check as -v does, and width limits the lines" {
	unset ENGRAMMA_VERBOSE
	"$SYNC" sync --yes demo >/dev/null
	local compact verbose
	compact="$("$SYNC" check 2>&1 | wc -l)"
	verbose="$("$SYNC" check -v 2>&1 | wc -l)"
	((verbose > compact))
	echo 'density = "detailed"' >"$CONFIG"
	[ "$("$SYNC" check 2>&1 | wc -l)" -eq "$verbose" ]
	echo "width = 50" >"$CONFIG"
	run "$SYNC" check
	local line longest=0
	while IFS= read -r line; do
		[[ "$line" == *"──"* ]] && ((${#line} > longest)) && longest=${#line}
	done <<<"$output"
	((longest > 0 && longest <= 50))
}

@test "progress plain keeps the live zone off in a terminal" {
	run_in_terminal 100 '\033' 'timeout 6 "$SYNC" check'
	[[ "$output" == *$'\e[?25l'* ]]
	echo 'progress = "plain"' >"$CONFIG"
	run_in_terminal 100 "" '"$SYNC" check'
	[[ "$output" != *$'\e[?25l'* ]]
}

@test "plain sync with color never keeps redirected-style progress in a terminal" {
	run_in_terminal 100 "" '"$SYNC" sync --yes demo --color=never --plain'
	[ "$status" -eq 0 ]
	[[ "$output" == *"all in place"* ]]
	[[ "$output" != *$'\e'* ]]
}

@test "prune never lists the finished branches without asking, --prune still deletes them" {
	"$SYNC" sync --yes demo >/dev/null
	git -C "$WORKSPACE/alpha" branch issue/finished
	echo 'prune = "never"' >"$CONFIG"
	run_in_terminal 100 'y\n' 'timeout 6 "$SYNC" sync --yes demo --plain'
	[[ "$output" != *"Delete these local branches"* ]]
	[[ "$output" == *"1 branch left: eng sync demo --prune deletes it"* ]]
	git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/finished
	run "$SYNC" sync --yes demo --prune
	refute git -C "$WORKSPACE/alpha" rev-parse --verify --quiet refs/heads/issue/finished
}

@test "fetch_timeout limits the wait for the archive remote" {
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add -A
	git -C "$ENGRAMMA_DIR" commit -qm archive
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin main
	echo "fetch_timeout = 1" >"$CONFIG"
	use_slow_fetch 6
	local started=$SECONDS
	run "$SYNC" check --refresh
	((SECONDS - started < 5))
}

@test "default_agents refuses an agent named twice" {
	run "$SYNC" config set default_agents claude,claude
	[ "$status" -eq 2 ]
	echo 'default_agents = "codex,codex"' >"$CONFIG"
	run "$SYNC" config
	[[ "$output" == *"default_agents"*"archive"*"default"* ]]
	[[ "$output" == *"default_agents = \"codex,codex\" in"* ]]
}

@test "a shared value reaches every computer and each one can have its own" {
	local shared="$ENGRAMMA_DIR/engramma.toml"
	printf '# Layout\nformat = 1\n' >"$shared"
	git -C "$ENGRAMMA_DIR" init -q
	run "$SYNC" config set theme light --shared
	[ "$status" -eq 0 ]
	[[ "$output" == *"theme = light shared in"*"eng sync shared"* ]]
	[ "$(cat "$shared")" = $'# Layout\nformat = 1\n\n[settings]\ntheme = "light"' ]
	[ ! -e "$CONFIG" ]
	run "$SYNC" config
	[[ "$output" == *"theme"*"light"*"shared"* ]]

	"$SYNC" config set theme mocha >/dev/null
	[ "$("$SYNC" config get theme)" = mocha ]
	run env ENGRAMMA_THEME=basic "$SYNC" config get theme
	[ "$output" = basic ]
	run "$SYNC" config set --shared logs_keep 7
	[ "$status" -eq 0 ]
	grep -qx 'logs_keep = 7' "$shared"
	run "$SYNC" config set theme basic --shared
	[[ "$output" == *"this computer keeps its own value: mocha"* ]]
	run "$SYNC" config unset theme
	[[ "$output" == *"shared value basic"* ]]
	[ "$("$SYNC" config get theme)" = basic ]

	"$SYNC" config unset theme --shared >/dev/null
	"$SYNC" config unset logs_keep --shared >/dev/null
	[ "$(cat "$shared")" = $'# Layout\nformat = 1' ]
	[ "$("$SYNC" config get theme)" = auto ]
}

@test "values of one computer are never shared and a bad shared value is reported" {
	printf 'format = 1\n\n[settings]\nwidth = 60\ntheme = "pink"\nnothing = true\n' >"$ENGRAMMA_DIR/engramma.toml"
	run "$SYNC" config
	[[ "$output" == *"width"*"100"*"default"* ]]
	[[ "$output" == *"width in engramma.toml of the archive has no effect"* ]]
	[[ "$output" == *'theme = "pink" in engramma.toml of the archive is not valid'* ]]
	[[ "$output" == *"unknown key 'nothing' in engramma.toml of the archive"* ]]
	for key in width icons threads session_start default_agents; do
		run "$SYNC" config set "$key" "$("$SYNC" config get "$key")" --shared
		[ "$status" -eq 2 ]
		[[ "$output" == *"belongs to each computer"* ]]
	done
}

@test "a settings file that is not TOML is reported with its line and never rewritten" {
	printf 'threads = 4\ntheme = light\n' >"$CONFIG"
	run "$SYNC" config
	[[ "$output" == *"config.toml, line 2:"*"None of its settings is in use"* ]]
	[[ "$output" == *"threads"*"3"*"default"* ]]
	run "$SYNC" config set threads 5
	[ "$status" -eq 1 ]
	[[ "$output" == *"line 2:"* ]]
	[ "$(cat "$CONFIG")" = $'threads = 4\ntheme = light' ]
}

@test "the app edits a free value, shares it and goes back to it" {
	printf 'format = 1\n' >"$ENGRAMMA_DIR/engramma.toml"
	git -C "$ENGRAMMA_DIR" init -q
	# An invalid number is explained and corrected on the same screen.
export TEST_ROOT
	run env -u CI -u NO_COLOR TERM=xterm-256color SHELL=/bin/bash bash -c '
		wait_for() { for ((i = 0; i < 80; i++)); do grep -q "$1" "$TEST_ROOT/frame" 2>/dev/null && sleep 0.2 && return; sleep 0.1; done; }
		{
			wait_for "logs_keep"; printf "/logs_keep\\t\\n"
			wait_for "Enter continue"; printf "\\025zero\\n"
			wait_for "is not valid"; printf "\\0257\\n"
			wait_for "logs_keep = 7"; printf "\\033[D\\033\\033"
		} | timeout 25 script -qefc "stty rows 34 cols 110; \"$SYNC\" --color never app settings" "$TEST_ROOT/frame"'
	[ "$status" -eq 0 ]
	[[ "$output" == *"logs_keep: a number from 1"*"'zero' is not valid"*"logs_keep = 7"* ]]
	grep -qE '^logs_keep = 7 ' "$CONFIG"

	run_in_terminal 110 '/logs_keep\t\033[F\n\033[D\033\033' 'stty rows 34; timeout 10 "$SYNC" --color never app settings'
	[[ "$output" == *"Remove from this computer (default 20)"*"Share 7 with every computer"*"logs_keep = 7 for every computer"* ]]
	grep -qx 'logs_keep = 7' "$ENGRAMMA_DIR/engramma.toml"

	"$SYNC" config set logs_keep 9 >/dev/null
	run_in_terminal 110 '/logs_keep\t\033[B\n\033[D\033\033' 'stty rows 34; timeout 10 "$SYNC" --color never app settings'
	[[ "$output" == *"Remove from this computer (shared value 7)"* ]]
	[ "$("$SYNC" config get logs_keep)" = 7 ]
	"$SYNC" config set threads 6 >/dev/null
	run_in_terminal 55 '/threads\t\033[B\033[B\033\033\033' 'stty rows 12; timeout 10 "$SYNC" --color never app settings'
	[ "$status" -eq 0 ]
	[[ "$output" == *"Remove from this computer"* ]]
	[[ "$output" != *"with every computer"* ]]
}

@test "only the setting changes, not the same name in a table or in a text" {
	local notes=$'[x]\ntheme = "keep"\nabout = """\ntheme = text\n"""'
	printf 'workspaces_root = """\\\n~/dev"""\n# theme = "auto"  # mine\n%s\n' "$notes" >"$CONFIG"
	run "$SYNC" config set theme mocha
	[ "$status" -eq 0 ]
	[ "$("$SYNC" config get theme)" = mocha ]
	grep -qE '^theme = "mocha" +# mine$' "$CONFIG"
	[[ "$(cat "$CONFIG")" == *"$notes" ]]
	run "$SYNC" config set workspaces_root '~/code'
	[ "$status" -eq 0 ]
	[ "$("$SYNC" config get workspaces_root)" = '~/code' ]
	"$SYNC" config unset theme >/dev/null
	[[ "$(cat "$CONFIG")" == *'# theme = "auto"'*"$notes" ]]
	printf '%s\n' "$notes" >"$CONFIG"
	"$SYNC" config unset theme >/dev/null
	[ "$(cat "$CONFIG")" = "$notes" ]
}

@test "a value no longer shared leaves the comments of the archive file" {
	local shared="$ENGRAMMA_DIR/engramma.toml"
	git -C "$ENGRAMMA_DIR" init -q
	printf 'format = 1\n\n# For everyone\n[settings]\n# Easier to read\ntheme = "light"\n\n[requires]\n' >"$shared"
	run "$SYNC" config unset theme --shared
	[ "$status" -eq 0 ]
	[ "$(cat "$shared")" = $'format = 1\n\n# For everyone\n[settings]\n# Easier to read\n\n[requires]' ]
	[ "$("$SYNC" config get theme)" = auto ]
	run "$SYNC" config unset theme --shared
	[ "$status" -eq 0 ]
}

@test "a shared value never creates the archive file" {
	rm "$ENGRAMMA_DIR/engramma.toml"
	git -C "$ENGRAMMA_DIR" init -q
	for action in "set theme light" "unset theme"; do
		# shellcheck disable=SC2086
		run "$SYNC" config $action --shared
		[ "$status" -eq 1 ]
		[ ! -e "$ENGRAMMA_DIR/engramma.toml" ]
	done
}

@test "a number too large to be written is refused" {
	run "$SYNC" config set logs_keep 99999999999999999999
	[ "$status" -eq 2 ]
	[[ "$output" == *"Invalid value for logs_keep"* ]]
	[ ! -e "$CONFIG" ]
}

@test "shared settings on one line are read and changed" {
	local shared="$ENGRAMMA_DIR/engramma.toml"
	git -C "$ENGRAMMA_DIR" init -q
	printf 'format = 1\nsettings = { theme = "basic", logs_keep = 7 }\n' >"$shared"
	[ "$("$SYNC" config get theme)" = basic ]
	"$SYNC" config set theme light --shared >/dev/null
	[ "$("$SYNC" config get theme)" = light ]
	"$SYNC" config unset theme --shared >/dev/null
	[ "$("$SYNC" config get theme)" = auto ]
	[ "$("$SYNC" config get logs_keep)" = 7 ]
}

@test "a note that starts like a setting is kept" {
	echo '# threads = 8 was too much for my laptop' >"$CONFIG"
	"$SYNC" config set threads 4 >/dev/null
	[ "$(cat "$CONFIG")" = $'# threads = 8 was too much for my laptop\nthreads = 4' ]
}

@test "the arrows move inside a value of the app and the cursor is on the screen" {
	run_in_terminal 110 '/workspaces_root\t\n\033[D\033[D\033[D\033[D\033[D\033[D\033[D\033[D\033[D\033[D/my\033[Hx\033[3~\010\n\033[D\033\033' \
		'stty rows 34; timeout 10 "$SYNC" --color never app settings'
	[ "$status" -eq 0 ]
	[ "$("$SYNC" config get workspaces_root)" = "/my/workspace" ]
	# Shown while typing, hidden on the screen that follows.
	[[ "$output" == *$'H\e[?25h'*$'\e[?25l'*"workspaces_root = /my/workspace"* ]]
}
