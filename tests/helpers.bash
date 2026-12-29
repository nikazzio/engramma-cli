# shellcheck shell=bash

PYTHON="$(command -v /usr/bin/python3 || command -v python3)"
export PYTHON
SYNC="${ENG_TEST_BINARY:-$BATS_TEST_DIRNAME/../target/release/eng}"
if [[ ! -x "$SYNC" ]]; then
	printf 'Engramma executable missing: %s. Run make rust-cli or set ENG_TEST_BINARY.\n' "$SYNC" >&2
	return 1
fi
SYNC="$(realpath "$SYNC")"
export SYNC
export TEST_PROGRAM_ROOT
TEST_PROGRAM_ROOT="$(realpath "$BATS_TEST_DIRNAME/..")"
if [[ "$SYNC" == */bin/eng && -d "${SYNC%/bin/eng}/completions" ]]; then
	TEST_PROGRAM_ROOT="${SYNC%/bin/eng}"
fi
# Bats 1.2 provides a run directory but no per-file directory.
TEST_TEMPLATE="${BATS_FILE_TMPDIR:-${BATS_RUN_TMPDIR:?}/${BATS_TEST_FILENAME##*/}}/template"

write_git_config() {
	cat >"$1" <<'EOF'
[user]
	name = Test
	email = test@example.com
[init]
	defaultBranch = main
[advice]
	detachedHead = false
EOF
}

# The fake remotes are the same in every test of a file: built once, then copied.
setup_file() {
	TEST_ROOT="$TEST_TEMPLATE"
	mkdir -p "$TEST_ROOT"
	export GIT_CONFIG_GLOBAL="$TEST_ROOT/gitconfig" GIT_CONFIG_NOSYSTEM=1
	write_git_config "$GIT_CONFIG_GLOBAL"
	make_remote alpha with-develop
	make_remote beta main-only
}

# Fails when the command succeeds. A plain `!` fails a test only on its last line.
refute() {
	if "$@"; then return 1; fi
}

setup_sandbox() {
	TEST_ROOT="$(mktemp -d)"
	cp -a "$TEST_TEMPLATE/." "$TEST_ROOT/"
	export HOME="$TEST_ROOT/home"
	export PATH="$HOME/.local/bin:$PATH"
	export XDG_CONFIG_HOME="$HOME/.config"
	export XDG_DATA_HOME="$HOME/.local/share"
	export XDG_STATE_HOME="$HOME/.local/state"
	export XDG_CACHE_HOME="$HOME/.cache"
	export ENGRAMMA_DIR="$TEST_ROOT/engramma"
	unset ENGRAMMA_DATA_DIR ENGRAMMA_UPDATED
	export ENGRAMMA_CLAUDE_HOME="$HOME/.claude"
	export CODEX_HOME="$HOME/.codex"
	export COPILOT_HOME="$HOME/.copilot"
	export ENGRAMMA_HOSTS_FILE="$TEST_ROOT/hosts"
	export GIT_CONFIG_GLOBAL="$TEST_ROOT/gitconfig"
	export GIT_CONFIG_NOSYSTEM=1
	export NO_COLOR=1
	# Tests read also what is already in place, shown only with --verbose.
	export ENGRAMMA_VERBOSE=1
	# The tests put their own tools on PATH: mise is not asked for its tools.
	export ENGRAMMA_NO_MISE=1
	# A real mise found on PATH keeps its data outside the sandbox home.
	export MISE_DATA_DIR="$TEST_ROOT/mise-data" MISE_STATE_DIR="$TEST_ROOT/mise-state" MISE_CACHE_DIR="$TEST_ROOT/mise-cache"
	# The mise engramma requires: a stub that knows no tools, already activated.
	export ENGRAMMA_MISE="$TEST_ROOT/mise-stub/mise"
	mkdir -p "$HOME" "$(dirname "$ENGRAMMA_MISE")"
	# shellcheck disable=SC2016 # the stub and the rc files get these lines literally
	printf '#!/bin/sh\n[ "$1" = ls ] && echo "{}"\nexit 0\n' >"$ENGRAMMA_MISE"
	chmod +x "$ENGRAMMA_MISE"
	# shellcheck disable=SC2016
	echo 'eval "$(mise activate bash)"' >"$HOME/.bashrc"
	# shellcheck disable=SC2016
	echo 'eval "$(mise activate zsh)"' >"$HOME/.zshrc"
	# shellcheck disable=SC2016
	echo 'fpath=("${XDG_DATA_HOME:-$HOME/.local/share}/zsh/site-functions" $fpath)' >"$HOME/.zshenv"

	WORKSPACE="$HOME/workspace/demo"
	NOTES="$ENGRAMMA_DIR/workspaces/demo"

	make_notes
}

# An installed program and a release server in local files, with one newer version.
fake_releases() {
	INSTALLED_VERSION=0.1.0-beta.41
	PUBLISHED_VERSION=0.1.0-beta.42
	PROGRAM="$TEST_ROOT/program"
	local version stem builds="$TEST_ROOT/build" releases="$TEST_ROOT/releases"
	mkdir -p "$PROGRAM"
	for version in "$INSTALLED_VERSION" "$PUBLISHED_VERSION"; do
		stem="engramma-$version-$(uname -m)-unknown-linux-musl"
		mkdir -p "$builds/$stem/bin" "$releases/v$version"
		cp "$SYNC" "$builds/$stem/bin/eng"
		# Bytes after the end of an executable make each version different.
		echo "$version" >>"$builds/$stem/bin/eng"
		echo "$version" >"$builds/$stem/VERSION"
		cat >"$builds/$stem/CHANGELOG.md" <<'NOTES'
## [0.1.0-beta.42](https://example.test/compare) (2026-12-18)

### Features

* add menus ([#41](https://example.test/issues/41)) ([1f323ea](https://example.test/commit/1f323ea))
* fix stale list ([b273c82](https://example.test/commit/b273c82)), closes [#27](https://example.test/issues/27)
* add menus ([#41](https://example.test/issues/41)) ([abcdef0](https://example.test/commit/abcdef0))
NOTES
		tar -czf "$releases/v$version/$stem.tar.gz" -C "$builds" "$stem/bin/eng" "$stem/VERSION" "$stem/CHANGELOG.md"
		(cd "$releases/v$version" && sha256sum "$stem.tar.gz" >SHA256SUMS)
	done
	cp -a "$builds/engramma-$INSTALLED_VERSION-$(uname -m)-unknown-linux-musl"/. "$PROGRAM/"
	printf '[{"tag_name":"v%s","draft":false},{"tag_name":"v%s","draft":false}]\n' "$INSTALLED_VERSION" "$PUBLISHED_VERSION" >"$TEST_ROOT/releases.json"
	export PROGRAM INSTALLED_VERSION PUBLISHED_VERSION
	export ENGRAMMA_RELEASES_API="file://$TEST_ROOT/releases.json" ENGRAMMA_DOWNLOADS="file://$releases"
}

teardown_sandbox() {
	rm -rf "$TEST_ROOT"
}

remote_path() {
	echo "$TEST_ROOT/remotes/$1.git"
}

make_remote() {
	local name="$1" kind="$2" seed="$TEST_ROOT/seeds/$1"
	git init --quiet "$seed"
	git -C "$seed" commit --quiet --allow-empty -m "init $name"
	if [[ "$kind" == with-develop ]]; then
		git -C "$seed" switch --quiet -c develop
		git -C "$seed" commit --quiet --allow-empty -m "develop work"
		git -C "$seed" switch --quiet main
	fi
	git clone --quiet --bare "$seed" "$(remote_path "$name")"
}

push_to_remote() {
	local name="$1" branch="$2" message="$3" seed="$TEST_ROOT/seeds/$1"
	git -C "$seed" switch --quiet "$branch" 2>/dev/null || git -C "$seed" switch --quiet -c "$branch"
	git -C "$seed" commit --quiet --allow-empty -m "$message"
	git -C "$seed" push --quiet "$(remote_path "$name")" "$branch"
}

make_notes() {
	mkdir -p "$NOTES/.claude" "$NOTES/docs" "$NOTES/repo-notes" "$NOTES/memory/_workspace" "$NOTES/memory/alpha"
	echo 'format = 1' >"$ENGRAMMA_DIR/engramma.toml"
	cat >"$NOTES/workspace.toml" <<EOF
hosts = ["localhost.demo.test"]

# repos of the demo workspace
[repos]
alpha = "$(remote_path alpha)"
beta = "$(remote_path beta)"
EOF
	echo "127.0.0.1 localhost.demo.test" >"$ENGRAMMA_HOSTS_FILE"
	echo "# demo" >"$NOTES/.claude/CLAUDE.md"
	echo "guide" >"$NOTES/docs/guide.md"
	echo "alpha note" >"$NOTES/repo-notes/alpha.md"
	echo "- memory" >"$NOTES/memory/_workspace/MEMORY.md"
	echo "- alpha memory" >"$NOTES/memory/alpha/MEMORY.md"
}

# Replaces a table of engramma.toml with the given lines. Without lines it goes away.
# MANIFEST names another file, such as a workspace.toml.
archive_table() {
	local file="${MANIFEST:-$ENGRAMMA_DIR/engramma.toml}" name="$1" rest
	shift
	rest="$(awk -v header="[$name]" '/^\[/ { skip = ($0 == header) } !skip' "$file")"
	printf '%s\n' "$rest" >"$file"
	(($# == 0)) || printf '%s\n' "" "[$name]" "$@" >>"$file"
}

# Adds a link to engramma.toml: <file> <destination> [merge] [@integration]
add_link() {
	local file="${MANIFEST:-$ENGRAMMA_DIR/engramma.toml}" option
	printf '%s\n' "" "[[links]]" "file = \"$1\"" "to = \"$2\"" >>"$file"
	for option in "${@:3}"; do
		case "$option" in
			merge) echo 'merge = true' >>"$file" ;;
			@*) echo "integration = \"${option#@}\"" >>"$file" ;;
		esac
	done
}

# Replaces the links of engramma.toml. Each argument has the words of add_link.
archive_links() {
	local entry words
	archive_table '[links]'
	for entry in "$@"; do
		read -ra words <<<"$entry"
		add_link "${words[@]}"
	done
}

# Lists a repository in a workspace, instead of the one with the same folder.
# MANIFEST names another workspace.toml. The table of the repositories comes last.
register_repo() {
	local file="${MANIFEST:-$NOTES/workspace.toml}"
	sed -i "/^$1 = /d" "$file"
	printf '%s = "%s"\n' "$1" "$2" >>"$file"
}

# Runs a command in a pseudo terminal of the given width, with colors and the
# live zone (CI turns it off), typing the given input.
# Compare visible breadcrumbs independently of theme transitions.
terminal_text() {
	# shellcheck disable=SC2154 # set by the run command of Bats
	printf '%s' "$output" | sed -E $'s/\033\\[[0-9;]*m//g; s/ +/ /g'
}

run_in_terminal() {
	local columns="$1" input="$2"
	shift 2
	command -v script >/dev/null || skip "script not installed"
	# shellcheck disable=SC2016 # expanded by the inner bash
	run env -u CI -u NO_COLOR TERM=xterm-256color SHELL=/bin/bash bash -c 'printf "$1" | script -qec "stty cols $2; $3" /dev/null' _ "$input" "$columns" "$*"
}

# A git that waits before every fetch, first on PATH.
use_slow_fetch() {
	local real
	real="$(command -v git)"
	mkdir -p "$TEST_ROOT/slow"
	printf '#!/bin/sh\ncase " $* " in *" fetch "*) touch "%s/slow/fetching"; sleep %s ;; esac\nexec %s "$@"\n' "$TEST_ROOT" "$1" "$real" >"$TEST_ROOT/slow/git"
	chmod +x "$TEST_ROOT/slow/git"
	export PATH="$TEST_ROOT/slow:$PATH"
}

memory_dir_for() {
	echo "$ENGRAMMA_CLAUDE_HOME/projects/$(printf '%s' "$1" | sed 's#[^A-Za-z0-9]#-#g')/memory"
}

current_branch() {
	git -C "$WORKSPACE/$1" branch --show-current
}

snapshot() {
	# Every run writes its log: the log folders are not a change.
	find "$HOME" -path '*/.git' -prune -o -path '*/engramma/logs' -prune -o -printf '%P %y %l\n' |
		grep -vxE '\.local(/state(/engramma)?)? d ' | sort
	local repo
	for repo in "$WORKSPACE"/*/; do
		[[ -d "$repo/.git" ]] || continue
		echo "$(basename "$repo") $(git -C "$repo" rev-parse HEAD) $(git -C "$repo" branch --show-current)"
		cat "$repo/.git/info/exclude"
	done
}

# Who solves the finding whose message contains the text, and the suggested command.
solution() {
	"$SYNC" check shared --json 2>/dev/null | "$PYTHON" -c '
import json, sys
for item in json.load(sys.stdin)["results"]:
    if sys.argv[1] in (item["message"] or ""):
        print(item.get("solved_by"), item["suggestion"])
' "$1"
}

# Runs a command in a terminal and types each input as soon as its condition holds.
# The input \003 is Ctrl+C. What the terminal shows is also in $TEST_ROOT/frame.
type_in_terminal() {
	command -v script >/dev/null || skip "script not installed"
	export TEST_ROOT
	rm -f "$TEST_ROOT/frame" "$TEST_ROOT/ended"
	# shellcheck disable=SC2016 # expanded by the inner bash
	run env -u CI -u NO_COLOR TERM=xterm-256color SHELL=/bin/bash bash -c '
		wait_for() { for ((i = 0; i < 100; i++)); do eval "$1" && return; sleep 0.1; done; }
		command="$1"
		shift
		{ while (($#)); do wait_for "$1"; printf "$2"; shift 2; done; wait_for "[ -e \"$TEST_ROOT/ended\" ]"; } |
			{ script -qefc "stty cols ${TEST_COLUMNS:-110}; exec env --default-signal=INT $command" "$TEST_ROOT/frame"; code=$?; touch "$TEST_ROOT/ended"; exit "$code"; }' _ "$@"
}

# Wait for the asynchronous file list before moving focus or opening private text.
type_in_app() {
	# shellcheck disable=SC2016 # expanded by the inner bash
	TEST_COLUMNS=150 type_in_terminal 'timeout 18 "$SYNC" --color never app' "$@"
	# shellcheck disable=SC2154 # set by the run command of Bats
	[ "$status" -eq 0 ]
}

# Condition of type_in_terminal: the terminal has shown the text, one or more times.
shown() {
	# shellcheck disable=SC2016 # expanded by type_in_terminal
	printf '[ "$(grep -oF -- "%s" "$TEST_ROOT/frame" 2>/dev/null | wc -l)" -ge %s ]' "$1" "${2:-1}"
}

# A program first on PATH that fails when its arguments contain the text.
fail_program() {
	local real
	real="$(command -v "$1")"
	mkdir -p "$TEST_ROOT/failing"
	printf '#!/bin/bash\n[[ "$*" != *"%s"* ]] || exit 1\nexec %s "$@"\n' "$2" "$real" >"$TEST_ROOT/failing/$1"
	chmod +x "$TEST_ROOT/failing/$1"
	export PATH="$TEST_ROOT/failing:$PATH"
}

# The programs of fail_program work again.
repair_programs() {
	rm -rf "$TEST_ROOT/failing"
	hash -r
}
