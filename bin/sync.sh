#!/usr/bin/env bash
set -uo pipefail

PROGRAM_DIR="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/.." && pwd)"
CLAUDE_HOME="${ENGRAMMA_CLAUDE_HOME:-$HOME/.claude}"
LIB_DIR="$PROGRAM_DIR/lib"

# shellcheck source=../lib/archive.sh
source "$LIB_DIR/archive.sh"
for argument in "$@"; do
	[[ "$argument" != -- ]] || break
	if [[ "$argument" == --version ]]; then
		printf 'Engramma %s\n' "$(cat "$PROGRAM_DIR/VERSION")"
		exit 0
	fi
done

HAS_ARCHIVE=true
ARCHIVE_PATH=""
select_archive "$@"
case $? in
	0) ;;
	2) HAS_ARCHIVE=false ;;
	*) exit 2 ;;
esac
EXPLICIT_ARCHIVE=false
if [[ "${1:-}" == --data-dir ]]; then
	EXPLICIT_ARCHIVE=true
	shift 2
fi
if $HAS_ARCHIVE && ! validate_archive; then
	HAS_ARCHIVE=false
	ARCHIVE_PATH="$ENGRAMMA_DIR"
	ENGRAMMA_DIR=""
fi
if [[ "${1:-}" == --print-data-dir ]]; then
	$HAS_ARCHIVE || { echo "$ARCHIVE_ERROR" >&2; exit 1; }
	(($# == 1)) || { echo "Usage: eng --print-data-dir" >&2; exit 2; }
	printf '%s\n' "$ENGRAMMA_DIR"
	exit 0
fi

PLAIN=false
NON_INTERACTIVE=false
JSON_OUTPUT=false
COLOR_FLAG=""
previous=""
for argument in "$@"; do
	[[ "$argument" != -- ]] || break
	[[ "$previous" != --color ]] || COLOR_FLAG="$argument"
	case "$argument" in
		--plain) PLAIN=true ;;
		--non-interactive) NON_INTERACTIVE=true ;;
		--json) JSON_OUTPUT=true PLAIN=true NON_INTERACTIVE=true ;;
		--color=*) COLOR_FLAG="${argument#--color=}" ;;
	esac
	previous="$argument"
done
unset previous
if [[ -n "$COLOR_FLAG" && ! "$COLOR_FLAG" =~ ^(auto|always|never)$ ]] || [[ " $* " == *" --color " && -z "$COLOR_FLAG" ]]; then
	echo "--color needs auto, always or never" >&2
	exit 2
fi
# With --json only the JSON document reaches stdout, through descriptor 3.
if $JSON_OUTPUT; then exec 3>&1 1>/dev/null; fi

# shellcheck source=../lib/config.sh
source "$LIB_DIR/config.sh"
# shellcheck source=../lib/ui.sh
source "$LIB_DIR/ui.sh"
# shellcheck source=../lib/agents.sh
source "$LIB_DIR/agents.sh"
# shellcheck source=../lib/workspace.sh
source "$LIB_DIR/workspace.sh"
# shellcheck source=../lib/destinations.sh
source "$LIB_DIR/destinations.sh"
# shellcheck source=../lib/links.sh
source "$LIB_DIR/links.sh"
# shellcheck source=../lib/memory.sh
source "$LIB_DIR/memory.sh"
# shellcheck source=../lib/environment.sh
source "$LIB_DIR/environment.sh"
# shellcheck source=../lib/repos.sh
source "$LIB_DIR/repos.sh"
# shellcheck source=../lib/detach.sh
source "$LIB_DIR/detach.sh"
# shellcheck source=../lib/installation.sh
source "$LIB_DIR/installation.sh"
# shellcheck source=../lib/global.sh
source "$LIB_DIR/global.sh"
# shellcheck source=../lib/codex.sh
source "$LIB_DIR/codex.sh"
# shellcheck source=../lib/copilot.sh
source "$LIB_DIR/copilot.sh"
# shellcheck source=../lib/engramma.sh
source "$LIB_DIR/engramma.sh"
# shellcheck source=../lib/commands.sh
source "$LIB_DIR/commands.sh"
# shellcheck source=../lib/standalone.sh
source "$LIB_DIR/standalone.sh"
# shellcheck source=../lib/wizard.sh
source "$LIB_DIR/wizard.sh"
# shellcheck source=../lib/tools.sh
source "$LIB_DIR/tools.sh"
# shellcheck source=../lib/integrations.sh
source "$LIB_DIR/integrations.sh"
# shellcheck source=../lib/session_start.sh
source "$LIB_DIR/session_start.sh"

# Names a workspace cannot take: eng <name> would run the command instead.
RESERVED_NAMES="check sync setup init list tools integrations agents save diff resolve note changes search update new add log config status detach help session-start global all"


usage() {
	cat <<EOF
eng: keeps notes, memory and agent configuration in a private Git archive
and links them to your projects, on every computer.

Usage: eng [--data-dir <archive>] [command] [workspace | global] [options]

Commands
  check [ws | global]      checks the local state: links, missing repos, changes to
                           save or to push. It is the default command: eng alone
                           checks this computer and the workspaces present, eng <ws>
                           only that workspace, eng global only this computer
  diff <ws>                preview archive files to save, push and receive
  resolve <ws>             review conflicting local and archive copies
  note <ws> [repo] <text>  append a personal note to the archive
  changes <ws>             show files changed since your last review
  search <query>           search instructions, notes and memory across all workspaces
  update                   upgrade the program to a verified release
  sync [ws | global]       receives the archive, updates the repos and links the context,
                           then saves and pushes the notes and memory of the workspaces.
                           Without a name it works on the workspaces already present.
                           Use sync global to apply the configuration of this computer.
  init [directory]         creates a new archive (default ~/engramma-data): Git, first
                           commit and remembered path. Then link a private repository
  setup [archive]          first run on a new computer: same as sync global. With the
                           Git address or directory of an existing archive it links
                           it (an address is cloned into ~/engramma-data)
  save <ws | global>       saves and pushes the changes of a workspace or of global right
                           away, in a dedicated commit, without downloading or touching repos
  list [ws]                the workspaces of the archive, with directory and repos
  tools [ws | global]      the mise and requires.txt tools: installed and missing
  tools install [ws|global]  mise installs the missing tools, at the requested version
  agents                   shows the selected agents and the memory state
  integrations             the agent integrations enabled in global/integrations.txt
                           (boost, caveman, code-review-graph, repomix) and what is missing
  new <ws> [directory]     creates an empty workspace; directory under the workspaces root
                           (workspaces_root, default ~/workspace; default: the name)
  add <ws> <url> [branch]  adds a repo to the workspace; eng sync clones it
  log                      shows the log of the last run
  config                   the settings of this computer: value, origin and meaning
  config get|set|unset     read, change or reset one setting (config set threads 6)
  config path|edit         where the settings file is, or open it in \$VISUAL/\$EDITOR
  status                   archive summary and suggested actions
    -v, --verbose          compare each project with its last known remote state
    --browse               select a project and inspect branches and local commits
    --short                prompt counts for files to save and commits to push
  detach <ws|global|all>   replaces the links with independent copies;
                           after detach all the archive can be deleted

Options
  --data-dir <dir>     before the command: use another archive for this run only
  -h, --help           general help or help for a single command
  --version            program version, without reading the archive
  --refresh            with check: update the remote state and verify SSH
  --wizard             with setup: open the guided configuration in the terminal
  --agents <list>      with setup: claude, codex, copilot (comma-separated) or none
  --claude-memory on|off  with setup: enable or disable memory sync
  --session-start <mode>  with setup: Claude Code hook, manual, off, check or update
  --integrations <list>   with setup: integrations of the archive active on this
                       computer (comma-separated), all or none
  --plain              static output without colours
  --color <when>       auto, always or never (default: color in eng config)
  --require-push       with save: report success only after Git confirms the push
  --json               with check and list: print the result as JSON (format version 1)
  --non-interactive    avoid interactive questions
  -n, --dry-run        show what it would do without doing it (init, sync, setup, detach)
  --uninstall          with detach all: also remove the untouched installation files
                       that Engramma recorded on this computer
  -v, --verbose        also show the checks that passed
  --repo <directory>   with sync of a workspace: update only the given repo
  --path <dir>         with sync of a single workspace: where its repos live on this
                       computer (saved in ~/.config/engramma/paths)
  -j, --jobs <n>       with sync: how many repos to clone or update at once
                       (default from ~/.config/engramma/config, otherwise 3)
  --prune              with sync: delete finished branches without asking
                       when their commits are on the remote

Exit status: 0 if the command succeeded, 1 if there is a problem, 2 for usage errors.

Workspaces: $(available_workspaces)
EOF
}

available_workspaces() {
	local dir names=()
	for dir in "$ENGRAMMA_DIR"/workspaces/*/; do
		[[ -d "$dir" ]] && names+=("$(basename "$dir")")
	done
	echo "${names[*]:-none}"
}

is_workspace() {
	[[ "$1" =~ ^[a-z0-9][a-z0-9._-]*$ && -d "$ENGRAMMA_DIR/workspaces/$1" ]]
}

command_help() {
	local syntax example
	case "$1" in
		check) syntax='check [workspace ... | global] [--refresh] [-v] [--json]'; example='eng check demo --json' ;;
		sync) syntax='sync [workspace ... | global] [-n] [-v] [--path <directory> | --repo <directory>] [-j <number>] [--prune]'; example='eng sync demo --dry-run' ;;
		setup) syntax='setup [<archive> [<destination>]] [--agents <list>] [--claude-memory on|off] [--session-start <mode>] [--integrations <list>] [-n] [-v] or setup --wizard [-n]'; example='eng setup --wizard' ;;
		init) syntax='init [<directory>] [-n]'; example='eng init ~/engramma-data' ;;
		detach) syntax='detach <workspace | global | all> [-n] [-v] [--uninstall with all]'; example='eng detach all --uninstall --dry-run' ;;
		list) syntax='list [workspace ...] [--json]'; example='eng list --json' ;;
		tools) syntax='tools [install] [workspace ... | global]'; example='eng tools install global' ;;
		agents) syntax='agents'; example='eng agents' ;;
		integrations) syntax='integrations'; example='eng integrations' ;;
		diff) syntax='diff <workspace>'; example='eng diff studio' ;;
		resolve) syntax='resolve <workspace>'; example='eng resolve studio' ;;
		note) syntax='note <workspace> [repo] <text>'; example='eng note studio "Review the release"' ;;
		changes) syntax='changes <workspace>'; example='eng changes studio' ;;
		search) syntax='search <query> [--workspace <ws>] [--scope all|instructions|notes|memory] [--limit <n>] [--json]'; example='eng search "release checklist" --scope notes' ;;
		update) syntax='update'; example='eng update' ;;
		save) syntax='save <workspace | global> [<message>] [--require-push]'; example='eng save demo "Update the notes"' ;;
		new) syntax='new <workspace> [<directory>]'; example='eng new demo clienti/demo' ;;
		add) syntax='add <workspace> <Git url> [<branch>]'; example='eng add demo git@example.org:team/app.git' ;;
		log) syntax='log'; example='eng log' ;;
		config) syntax='config [path | get <key> | set <key> <value> | unset <key> | edit]'; example='eng config set threads 6' ;;
		status) syntax='status [--short | --verbose | --browse]'; example='eng status --short' ;;
		session-start) syntax='session-start'; example='eng session-start' ;;
		*) fail_usage "Unknown command: $1" ;;
	esac
	printf 'Usage: eng %s\nExample: %s\n\nCommon options: --plain, --non-interactive, --version. General help: eng --help\n' "$syntax" "$example"
	if [[ "$1" == sync ]]; then
		printf '\nWithout a name, it syncs the workspaces present. For this computer use eng setup or eng sync global.\n'
	fi
}

# A usage error, in the style of the other outcomes: the reason after the
# failure icon, the help command under it.
fail_usage() {
	JSON_READY=false
	echo " ${RED}$ICON_ERR${RESET} $1" >&2
	echo "   ${DIM}help:${RESET} ${CMD}eng ${EXPLICIT_COMMAND:+$EXPLICIT_COMMAND }--help${RESET}" >&2
	exit 2
}

# The same message wherever a workspace name is unknown; $2 = global when the
# command also accepts global.
unknown_workspace() {
	fail_usage "Unknown workspace: '$1' (available: $(available_workspaces)${2:+, or global})"
}

COMMAND=check
EXPLICIT_COMMAND=""
MODE=check
REQUESTED_WIZARD=false
REQUESTED_AGENTS=""
REQUESTED_CLAUDE_MEMORY=""
REQUESTED_PATH=""
REQUESTED_REPO=""
REQUESTED_JOBS=""
SEARCH_WORKSPACE=""
SEARCH_SCOPE="all"
SEARCH_LIMIT="30"
REQUIRE_PUSH=false
REQUESTED_UNINSTALL=false
PRUNE=false
STATUS_SHORT=false
STATUS_VERBOSE=false
STATUS_BROWSE=false
AGENTS_LOADED=false
REFRESH=false
TOOLS_INSTALL=false
TOOLS_GLOBAL=false
WORKSPACES=()
BACKUP_STAMP="$(date +%Y-%m-%d-%H%M%S)"
BACKUP_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/engramma/backup"

while :; do
	case "${1:-}" in
		--plain | --non-interactive | --json | --color=*) shift ;;
		--color) shift 2 ;;
		*) break ;;
	esac
done
# Help stays readable with --json.
if $JSON_OUTPUT && [[ " $* " == *" help "* || " $* " == *" -h "* || " $* " == *" --help "* ]]; then exec 1>&3; fi
case "${1:-}" in
	help)
		case $# in
			1) usage ;;
			2) command_help "$2" ;;
			*) fail_usage 'Usage: eng help [command]' ;;
		esac
		exit 0
		;;
	check | sync | setup | init | detach | list | session-start | status | tools | save | diff | resolve | note | changes | search | update | new | add | log | config | integrations | agents)
		COMMAND="$1"
		EXPLICIT_COMMAND="$1"
		shift
		;;
esac
for argument in "$@"; do
	[[ "$argument" != -- ]] || break
	case "$argument" in
		-h | --help)
			if [[ -n "$EXPLICIT_COMMAND" ]]; then command_help "$EXPLICIT_COMMAND"; else usage; fi
			exit 0
			;;
	esac
done

while [[ $# -gt 0 ]]; do
	case "$1" in
		--)
			[[ "$COMMAND" == note || "$COMMAND" == search ]] || fail_usage "Unexpected --"
			shift
			WORKSPACES+=("$@")
			break
			;;
		--plain | --non-interactive | --json | --color=*) ;;
		--color) shift ;;
		-n | --dry-run) MODE=dry ;;
		-v | --verbose)
			case "$COMMAND" in
				check | sync | setup | detach) VERBOSE=true ;;
				status) STATUS_VERBOSE=true ;;
				*) fail_usage "eng $COMMAND does not accept options: $1" ;;
			esac
			;;
		--refresh) REFRESH=true ;;
		--wizard)
			[[ "$COMMAND" == setup ]] || fail_usage "--wizard only works with setup"
			REQUESTED_WIZARD=true
			;;
		--agents)
			[[ "$COMMAND" == setup ]] || fail_usage "--agents only works with setup"
			valid_agent_list "${2:-}" || fail_usage "Choose claude, codex, copilot (comma-separated) or none"
			REQUESTED_AGENTS="$2"
			shift
			;;
		--integrations)
			[[ "$COMMAND" == setup ]] || fail_usage "--integrations only works with setup"
			valid_integration_selection "${2:-}" || fail_usage "Choose integrations of the archive (comma-separated), all or none"
			REQUESTED_INTEGRATIONS="$2"
			shift
			;;
		--session-start)
			[[ "$COMMAND" == setup ]] || fail_usage "--session-start only works with setup"
			[[ -n "${2:-}" && " $SESSION_START_MODES " == *" $2 "* ]] || fail_usage "--session-start needs manual, off, check or update"
			REQUESTED_SESSION_START="$2"
			shift
			;;
		--claude-memory)
			[[ "$COMMAND" == setup ]] || fail_usage "--claude-memory only works with setup"
			[[ "${2:-}" =~ ^(on|off)$ ]] || fail_usage "--claude-memory needs on or off"
			REQUESTED_CLAUDE_MEMORY="$2"
			shift
			;;
		--repo)
			[[ $# -ge 2 && -n "$2" && "$2" != -* ]] || fail_usage "Missing directory after --repo"
			REQUESTED_REPO="$2"
			shift
			;;
		--path)
			[[ $# -ge 2 && -n "$2" && "$2" != -* ]] || fail_usage "Missing directory after --path"
			REQUESTED_PATH="$2"
			shift
			;;
		-j | --jobs)
			[[ $# -ge 2 && "$2" =~ ^[1-9][0-9]*$ ]] || fail_usage "Missing number after $1 (e.g. $1 4)"
			REQUESTED_JOBS="$2"
			shift
			;;
		--require-push)
			[[ "$COMMAND" == save ]] || fail_usage "--require-push only works with save"
			REQUIRE_PUSH=true
			;;
		--uninstall) REQUESTED_UNINSTALL=true ;;
		--prune) PRUNE=true ;;
		--browse)
			[[ "$COMMAND" == status ]] || fail_usage "--browse only works with status"
			STATUS_BROWSE=true STATUS_VERBOSE=true
			;;
		--short)
			[[ "$COMMAND" == status ]] || fail_usage "--short only works with status"
			STATUS_SHORT=true
			;;
		--workspace)
			[[ "$COMMAND" == search ]] || fail_usage "--workspace only works with search"
			[[ $# -ge 2 && -n "$2" && "$2" != -* ]] || fail_usage "Missing workspace after --workspace"
			SEARCH_WORKSPACE="$2"
			shift
			;;
		--scope)
			[[ "$COMMAND" == search ]] || fail_usage "--scope only works with search"
			[[ "${2:-}" =~ ^(all|instructions|notes|memory)$ ]] || fail_usage "--scope needs all, instructions, notes or memory"
			SEARCH_SCOPE="$2"
			shift
			;;
		--limit)
			[[ "$COMMAND" == search ]] || fail_usage "--limit only works with search"
			[[ "${2:-}" =~ ^[1-9][0-9]*$ ]] || fail_usage "Missing number after --limit"
			SEARCH_LIMIT="$2"
			shift
			;;
		-*)
			case "$COMMAND" in
				save | new | add | init | log | config | integrations | agents | session-start | status)
					fail_usage "eng $COMMAND does not accept options: $1"
					;;
				*) fail_usage "Unknown option: $1" ;;
			esac
			;;
		*) WORKSPACES+=("$1") ;;
		esac
	shift
done
use_output_style

case "$COMMAND" in
	sync | setup | detach) [[ "$MODE" == dry ]] || MODE=run ;;
	init) ;;
	*) [[ "$MODE" != dry ]] || fail_usage "--dry-run only works with init, sync, setup and detach" ;;
esac
if $REQUESTED_UNINSTALL &&
	[[ "$COMMAND" != detach || ${#WORKSPACES[@]} -ne 1 || "${WORKSPACES[0]:-}" != all ]]; then
	fail_usage "--uninstall works only with detach all"
fi
if $REFRESH && [[ "$COMMAND" != check ]]; then
	fail_usage "--refresh only works with check"
fi
if $JSON_OUTPUT && [[ "$COMMAND" != check && "$COMMAND" != list && "$COMMAND" != search ]]; then
	fail_usage "--json only works with check, list and search"
fi
if $JSON_OUTPUT && [[ "$COMMAND" == check ]]; then JSON_READY=true; fi
if [[ -n "$REQUESTED_JOBS" ]] || $PRUNE; then
	[[ "$COMMAND" == sync && "${WORKSPACES[0]:-}" != global ]] || fail_usage "--jobs and --prune only work with sync"
fi
if [[ -n "$REQUESTED_REPO" ]]; then
	[[ "$COMMAND" == sync && ${#WORKSPACES[@]} -eq 1 && "${WORKSPACES[0]}" != global ]] ||
		fail_usage "--repo works only with sync of a named workspace"
	[[ -z "$REQUESTED_PATH" ]] || fail_usage "--repo and --path cannot be used together"
fi
if [[ -n "$REQUESTED_PATH" ]]; then
	[[ "$COMMAND" == sync && ${#WORKSPACES[@]} -eq 1 && "${WORKSPACES[0]}" != global ]] || fail_usage "--path only works with sync of a single workspace"
	[[ ! "$REQUESTED_PATH" =~ [[:space:]] ]] || fail_usage "The directory cannot contain spaces: '$REQUESTED_PATH'"
fi

if $STATUS_SHORT && $STATUS_VERBOSE; then fail_usage "--short and --verbose cannot be combined"; fi
if $STATUS_BROWSE && { [[ ! -t 0 || ! -t 1 || "${TERM:-dumb}" == dumb ]] || $NON_INTERACTIVE || $PLAIN; }; then fail_usage "--browse needs an interactive terminal"; fi
if $NON_INTERACTIVE; then export GIT_TERMINAL_PROMPT=0; fi
NETWORK_CHECKS=false
if [[ "$MODE" == run ]] || $REFRESH; then NETWORK_CHECKS=true; fi
if [[ "$MODE" == dry || "$COMMAND" == check || "$COMMAND" == diff || "$COMMAND" == resolve || "$COMMAND" == status ]]; then
	export GIT_OPTIONAL_LOCKS=0 MISE_OFFLINE=1
fi

if [[ "$REQUESTED_CLAUDE_MEMORY" == on && -n "$REQUESTED_AGENTS" ]] &&
	! agent_in_list "$REQUESTED_AGENTS" claude; then
	fail_usage "To sync memory, also select Claude"
fi

case "$COMMAND" in
	init)
		((${#WORKSPACES[@]} <= 1)) || fail_usage "Usage: eng init [directory]"
		init_archive "${WORKSPACES[0]:-}"
		exit $?
		;;
	setup)
		((${#WORKSPACES[@]} <= 2)) || fail_usage "Usage: eng setup [<address or directory> [destination]]"
		if $REQUESTED_WIZARD; then
			$IS_INTERACTIVE || fail_usage "--wizard needs an interactive terminal"
			[[ -z "$REQUESTED_AGENTS$REQUESTED_CLAUDE_MEMORY$REQUESTED_INTEGRATIONS$REQUESTED_SESSION_START" && ${#WORKSPACES[@]} -eq 0 ]] ||
				fail_usage "With --wizard, choose the archive and agents during the guided setup"
		fi
		if $REQUESTED_WIZARD || automatic_setup_wizard; then run_setup_wizard; exit $?; fi
		if ((${#WORKSPACES[@]})); then
			attach_archive "${WORKSPACES[@]}"
			exit $?
		fi
		;;
	update | log | integrations | agents | session-start | status)
		((${#WORKSPACES[@]} == 0)) || fail_usage "eng $COMMAND does not accept arguments"
		;;
	save | new | add | note | diff | resolve | changes)
		case "$COMMAND:${#WORKSPACES[@]}" in
			resolve:1 | diff:1 | changes:1 | note:2 | note:3 | save:1 | save:2 | new:1 | new:2 | add:2 | add:3) ;;
			*) fail_usage "Invalid number of arguments for eng $COMMAND" ;;
		esac
		;;
	tools)
		if [[ "${WORKSPACES[0]:-}" == install ]]; then
			TOOLS_INSTALL=true
			WORKSPACES=("${WORKSPACES[@]:1}")
		fi
		;;
	detach)
		((${#WORKSPACES[@]} == 1)) || fail_usage "eng detach needs a workspace, or global or all"
		;;
	search)
		((${#WORKSPACES[@]} >= 1)) || fail_usage "Usage: eng search <query> [--workspace <ws>] [--scope all|instructions|notes|memory] [--limit <n>] [--json]"
		;;
esac

if [[ "$COMMAND" == update ]]; then
	output_width
	ENGRAMMA_BRAND="$(brand engramma)" ENGRAMMA_STYLE_TITLE="$TITLE" ENGRAMMA_STYLE_MUTED="$DIM" \
		ENGRAMMA_STYLE_OK="$GREEN" ENGRAMMA_STYLE_DONE="$DONE" ENGRAMMA_STYLE_ERROR="$RED" ENGRAMMA_STYLE_RESET="$RESET" \
		ENGRAMMA_ICON_OK="$ICON_OK" ENGRAMMA_ICON_DONE="$ICON_DONE" ENGRAMMA_ICON_ERR="$ICON_ERR" ENGRAMMA_ICON_ARROW="$ICON_ARROW" \
		ENGRAMMA_WIDTH="$OUTPUT_WIDTH" \
		python3 "$LIB_DIR/update.py" "$PROGRAM_DIR" "${ENGRAMMA_DIR:-}"
	exit $?
fi
if [[ "$COMMAND" == log ]]; then show_last_log; exit $?; fi
if [[ "$COMMAND" == config ]]; then config_command "${WORKSPACES[@]}"; exit $?; fi
if ! $HAS_ARCHIVE; then
	if [[ "$COMMAND" == list && $JSON_OUTPUT == true ]] || [[ "$COMMAND" == search ]]; then
		echo "$ARCHIVE_ERROR" >&2
		exit 1
	fi
	if [[ -n "$REQUESTED_AGENTS$REQUESTED_CLAUDE_MEMORY$REQUESTED_INTEGRATIONS" ]]; then
		say_fail "$ARCHIVE_ERROR"
		exit 1
	fi
	run_without_archive
fi
if [[ "$COMMAND" == search ]]; then
	search_query="${WORKSPACES[*]}"
	search_args=(search "$ENGRAMMA_DIR" "$search_query" --scope "$SEARCH_SCOPE" --limit "$SEARCH_LIMIT")
	[[ -n "$SEARCH_WORKSPACE" ]] && search_args+=(--workspace "$SEARCH_WORKSPACE")
	if $JSON_OUTPUT; then
		"$PYTHON" -I "$LIB_DIR/search.py" "${search_args[@]}" --json >&3
	else
		"$PYTHON" -I "$LIB_DIR/search.py" "${search_args[@]}"
	fi
	exit $?
fi
if [[ "$COMMAND" == status ]] && $STATUS_SHORT; then status_line; exit 0; fi

case "$COMMAND" in
	note | changes | resolve | save | new | add | session-start) lock_archive || exit 1 ;;
	sync | setup | detach) [[ "$MODE" == dry ]] || lock_archive || exit 1 ;;
	check) ! $REFRESH || lock_archive || exit 1 ;;
esac

case "$COMMAND" in
	detach | list | new | add) ;;
	*)
		load_agent_profile && load_integration_profile || exit 1
		AGENTS_LOADED=true
		;;
esac
if [[ -n "$REQUESTED_AGENTS$REQUESTED_CLAUDE_MEMORY" ]]; then resolve_agent_request; fi

case "$COMMAND" in
	note | diff | changes | resolve)
		is_workspace "${WORKSPACES[0]}" || unknown_workspace "${WORKSPACES[0]}"
		WORKSPACE_NAME="${WORKSPACES[0]}" WORKSPACE_NOTES_DIR="$ENGRAMMA_DIR/workspaces/${WORKSPACES[0]}"
		case "$COMMAND" in
			note) append_note "${WORKSPACES[@]:1}"; exit $? ;;
			diff) workspace_diff; exit $? ;;
			changes) workspace_changes; exit $? ;;
		esac
		;;
	agents) agents_command; exit $? ;;
	save | new | add)
		command_title "$COMMAND ${WORKSPACES[0]:-}" "$(tilde "$ENGRAMMA_DIR")"
		case "$COMMAND" in
			save)
				start_log
				log_line "Engramma · save ${WORKSPACES[0]}"
				save_engramma "${WORKSPACES[@]}"
				save_status=$?
				log_line "Engramma · save · result $save_status"
				print_memory_inventory
				exit "$save_status"
				;;
			new) new_workspace "${WORKSPACES[@]}" ;;
			add) add_repo "${WORKSPACES[@]}" ;;
		esac
		exit $?
		;;
	integrations) integrations_command; exit $? ;;
esac

# global is the configuration of the computer, named like a workspace.
HEADER="$COMMAND"
for name in "${WORKSPACES[@]}"; do
	[[ "$name" == global ]] || continue
	((${#WORKSPACES[@]} == 1)) || fail_usage "global must be used alone: eng $COMMAND global"
	HEADER="$COMMAND global"
	case "$COMMAND" in
		sync | check) COMMAND=setup ;;
		detach) COMMAND=detach-global ;;
		tools) TOOLS_GLOBAL=true ;;
		*) fail_usage "eng $COMMAND does not accept global" ;;
	esac
	WORKSPACES=()
	break
done

if [[ "$COMMAND" == detach && "${WORKSPACES[0]}" == all ]]; then
	COMMAND=detach-all
	if $REQUESTED_UNINSTALL; then COMMAND=uninstall; fi
	WORKSPACES=()
fi

for name in "${WORKSPACES[@]}"; do
	is_workspace "$name" || unknown_workspace "$name"
done
REPO_JOBS="${REQUESTED_JOBS:-$(configured_repo_jobs)}"

load_workspace() {
	WORKSPACE_NAME="$1"
	WORKSPACE_NOTES_DIR="$ENGRAMMA_DIR/workspaces/$WORKSPACE_NAME"
	resolve_workspace_dir
}

# Each workspace with its folder and its repos, read from engramma only: no
# network, nothing changed.
# A linked worktree has a .git file. Verify it refers to a real checkout.
checkout_present() {
	[[ ! -L "$1" ]] || return 1
	[[ -d "$1/.git" ]] || {
		[[ -f "$1/.git" ]] && git rev-parse --resolve-git-dir "$1/.git" >/dev/null 2>&1
	}
}

list_workspaces_json() {
	local name entry folder url branch present cloned workspaces=() repos=()
	for name in "$@"; do
		load_workspace "$name"
		present=0
		[[ -d "$WORKSPACE_DIR" ]] && present=1
		workspaces+=("$name"$'\x1f'"$WORKSPACE_DIR"$'\x1f'"$present")
		while IFS= read -r entry; do
			read -r folder url branch <<<"$entry"
			[[ -n "$folder" ]] || continue
			cloned=0
			checkout_present "$WORKSPACE_DIR/$folder" && cloned=1
			repos+=("$name"$'\x1f'"$folder"$'\x1f'"$url"$'\x1f'"${branch:-}"$'\x1f'"$cloned")
		done < <(repo_entries)
	done
	{
		((${#workspaces[@]})) && printf '%s\x1e' "${workspaces[@]}"
		printf '\x1d'
		((${#repos[@]})) && printf '%s\x1e' "${repos[@]}"
	} | python3 "$LIB_DIR/json_report.py" list >&3
}

list_workspaces() {
	local names=("$@") name entry folder url branch shown where repo_dir mark
	if ((${#names[@]} == 0)); then
		read -ra names <<<"$(available_workspaces)"
		[[ "${names[*]}" != none ]] || is_workspace none || names=()
	fi
	if $JSON_OUTPUT; then
		list_workspaces_json "${names[@]}"
		return
	fi
	for name in "${names[@]}"; do
		load_workspace "$name"
		if [[ -d "$WORKSPACE_DIR" ]]; then
			where="$(path "$WORKSPACE_DIR")"
		else
			where="${DIM}$(tilde "$WORKSPACE_DIR") · not on this computer${RESET}"
		fi
		echo ""
		echo " ${REPO}$name${RESET}  $where"
		local entries=() width=0
		mapfile -t entries < <(repo_entries)
		for entry in "${entries[@]}"; do
			read -r folder _ <<<"$entry"
			((${#folder} > width)) && width=${#folder}
		done
		for entry in "${entries[@]}"; do
			read -r folder url branch <<<"$entry"
			[[ -n "$folder" ]] || continue
			shown="${url#*@}" shown="${shown#*://}" shown="${shown/://}" shown="${shown%.git}"
			repo_dir="$WORKSPACE_DIR/$folder"
			if checkout_present "$repo_dir"; then
				mark="${GREEN}$ICON_ON${RESET}"
			else
				mark="${DIM}$ICON_OFF${RESET}"
			fi
			printf '   %s %s%-*s%s  %s%-8s%s %s%s%s\n' "$mark" "$TEXT" "$width" "$folder" "$RESET" \
				"$REF" "${branch:-auto}" "$RESET" "$DIM" "$shown" "$RESET"
		done
	done
	echo ""
	echo "   ${GREEN}$ICON_ON${RESET} ${DIM}cloned on this computer   ${RESET}${DIM}$ICON_OFF not cloned yet · auto = develop if it exists, otherwise main${RESET}"
}

# Stack the two sides when the terminal is too narrow for aligned columns.
handoff_row() {
	local name="$1" here="$2" there="$3" color="$4" connector="━━━━▶"
	[[ "$ICON_SET" != ascii ]] || connector="---->"
	if ((OUTPUT_WIDTH < 68 || ${#name} > 23 || ${#here} > 23)); then
		printf '  %s%s%s\n    %s  %s  %s%s%s\n' "$TEXT" "$name" "$RESET" "$here" "$connector" "$color" "$there" "$RESET"
	else
		printf '  %-23s %-23s %s%s%s  %s%s%s\n' "$name" "$here" "$DIM" "$connector" "$RESET" "$color" "$there" "$RESET"
	fi
}

status_summary() {
	local changed ahead=0 behind=0 workspace_count=0 repo_count=0 name entry folder line received
	changed="$(engramma_changed_files)"
	local upstream=false detail
	local -a project_work=() rows=() labels=() directories=()
	local here there color counts detail_start archive_remote
	if has_engramma_remote; then
		upstream=true
		ahead="$(engramma_count '@{upstream}..HEAD')"
		behind="$(engramma_count 'HEAD..@{upstream}')"
	fi
	if ((changed == 0 && ahead == 0)); then
		if $upstream; then line="${GREEN}$ICON_OK${RESET} all saved and sent"; else line="local archive only"; fi
	else
		line=""
		((changed)) && line+="${YELLOW}$ICON_ON$changed${RESET} to save"
		((ahead)) && line+="${line:+ }${YELLOW}$ICON_UP$ahead${RESET} to send"
	fi
	((behind)) && line+=" ${CYAN}$ICON_DOWN$behind${RESET} to receive"
	while read -r name; do
		[[ -n "$name" ]] || continue
		load_workspace "$name"
		workspace_count=$((workspace_count + 1))
		while IFS= read -r entry; do
			read -r folder _ <<<"$entry"
			case "$folder" in "" | . | .. | .git | _workspace | -* | */* | *[[:cntrl:]]*) continue ;; esac
			checkout_present "$WORKSPACE_DIR/$folder" || continue
			repo_count=$((repo_count + 1))
			$STATUS_VERBOSE || continue
			detail_start=${#project_work[@]}
			while IFS= read -r detail; do
				project_work+=("$name/$folder  $detail")
			done < <(repo_unsaved_work "$WORKSPACE_DIR/$folder")
			here="Clean working copy" there="No tracked upstream" color="$YELLOW"
			counts="$(git -C "$WORKSPACE_DIR/$folder" rev-list --left-right --count 'HEAD...@{upstream}' 2>/dev/null)" || counts=""
			if [[ -n "$counts" ]]; then
				local sent pending
				read -r sent pending <<<"$counts"
				there="Aligned" color="$GREEN"
				if ((sent || pending)); then there="$sent to send / $pending to receive" color="$YELLOW"; fi
			fi
			if ((${#project_work[@]} > detail_start)); then here="Local work (see below)"; color="$YELLOW"; fi
			if $STATUS_BROWSE; then labels+=("$name/$folder"); directories+=("$WORKSPACE_DIR/$folder"); fi
			rows+=("$name/$folder" "$here" "$there" "$color")
		done < <(repo_entries)
	done < <(present_workspaces)
	local inventory
	inventory="$(plural "$workspace_count" workspace) · $(plural "$repo_count" repo) on this computer"
	if received="$(archive_last_fetch)"; then
		inventory+=" · last fetch $received"
	fi
	if $STATUS_VERBOSE; then
		printf '\n  %s  %sEnd of session%s\n  %s%s · last known references%s\n\n' "$(brand engramma)" "$TITLE" "$RESET" "$DIM" "$inventory" "$RESET"
		if ((OUTPUT_WIDTH >= 68)); then printf '  %-23s %-23s        %s\n' "PROJECT" "THIS COMPUTER" "REMOTE"; else echo "  THIS COMPUTER -> REMOTE"; fi
		archive_remote="No tracked upstream" color="$YELLOW"
		if $upstream; then
			archive_remote="$ahead to send / $behind to receive"
			if ((ahead == 0 && behind == 0)); then archive_remote="Aligned"; color="$GREEN"; fi
		fi
		handoff_row "Notes and rules" "$(plural "$changed" 'changed file')" "$archive_remote" "$color"
		local index
		for ((index=0; index<${#rows[@]}; index+=4)); do handoff_row "${rows[@]:index:4}"; done
		echo
		if ! $upstream; then
			echo "  Your archive has no tracked remote branch."
		elif ((changed || ahead)); then
			printf '  Before switching computers: %s to save, %s to send.\n' "$(plural "$changed" file)" "$(plural "$ahead" commit)"
		else
			echo "  Your saved notes are on the last known remote branch."
		fi
		if ((${#project_work[@]})); then
			echo "  The project work listed below is still local."
		fi
	else
		echo "$(brand engramma)  ${TITLE}Archive${RESET}  $line · $inventory"
	fi
	$upstream || $STATUS_VERBOSE || echo "  No upstream configured for this archive."
	if ((${#project_work[@]})); then
		echo "  Project code · local work (last known Git references)"
		printf '    %s\n' "${project_work[@]}"
	fi
	((changed)) && echo "  ${DIM}save:${RESET} $(engramma_save_commands)"
	((ahead && !changed)) && echo "  ${DIM}send:${RESET} ${CMD}git -C $(shell_path "$ENGRAMMA_DIR") push${RESET}"
	((behind)) && echo "  ${DIM}receive:${RESET} ${CMD}eng sync${RESET}"
	if $STATUS_BROWSE; then
		local choice directory commits
		if ((${#labels[@]} == 0)); then echo "  No local projects to browse."; return 0; fi
		while choice="$("$PYTHON" "$LIB_DIR/terminal_picker.py" single "Project details" "" "${labels[@]}")"; do
			directory="${directories[choice]}"
			printf '\n  %s%s%s\n' "$TITLE" "${labels[choice]}" "$RESET"
			git -C "$directory" --no-pager status --short --branch
			printf '  Local branches and their upstreams\n'
			git -C "$directory" --no-pager branch -vv --no-color
			printf '  Commits absent from known remote branches (latest 20)\n'
			commits="$(git -C "$directory" --no-pager log --oneline -20 HEAD --branches --not --remotes)" || return 1
			printf '    %s\n' "${commits:-None}"
			local answer
			printf '  Enter returns to projects; q exits. '
			IFS= read -r answer || break
			[[ "$answer" != q ]] || break
		done
	fi
	return 0
}

# How long ago the archive last fetched from its remote, from FETCH_HEAD.
archive_last_fetch() {
	local fetched seconds
	fetched="$(stat -c %Y "$(engramma_git rev-parse --path-format=absolute --git-path FETCH_HEAD 2>/dev/null)" 2>/dev/null)" || return 1
	seconds=$(($(date +%s) - fetched))
	if ((seconds < 60)); then
		echo "just now"
	elif ((seconds < 3600)); then
		echo "$(plural $((seconds / 60)) minute) ago"
	elif ((seconds < 86400)); then
		echo "$(plural $((seconds / 3600)) hour) ago"
	else
		echo "$(plural $((seconds / 86400)) day) ago"
	fi
}

# The workspaces already set up on this computer: their folder exists.
present_workspaces() {
	local notes_dir
	for notes_dir in "$ENGRAMMA_DIR"/workspaces/*/; do
		[[ -d "$notes_dir" ]] || continue
		load_workspace "$(basename "$notes_dir")"
		[[ -d "$WORKSPACE_DIR" ]] && echo "$WORKSPACE_NAME"
	done
	return 0
}

setup_workstation() {
	heading "THIS COMPUTER"
	block "engramma" "$(tilde "$ENGRAMMA_DIR")"
	report_engramma
	ensure_engramma_command
	report_config
	if [[ "$MODE" == run && ! -e "$CONFIG_FILE" ]]; then
		if ensure_config_file; then
			ok "settings file with every key commented: $(path "$CONFIG_FILE") ${DIM}(eng config edit)${RESET}"
		else
			problem "cannot write the settings file $(path "$CONFIG_FILE")"
		fi
	fi
	use_mise_tools
	block "tools" "mise · global/requires.txt" "tool"
	ensure_mise
	check_global_commands
	block "configuration" "global/ · skills/" "file"
	if agent_enabled claude; then link_skills; fi
	link_global
	section "absolute paths"
	check_absolute_paths "$GLOBAL_DIR" "$ENGRAMMA_DIR/skills"
	heading "AGENTS"
	if agent_enabled claude; then
		block "claude code" "memory: $CLAUDE_MEMORY" "check"
		check_selected_agent claude
		check_claude_marketplaces
		check_claude_plugins
		report_session_start_hook
	elif [[ -n "$REQUESTED_SESSION_START" ]]; then
		block "claude code" "not selected"
		problem "--session-start needs Claude Code among the agents of this computer"
	fi
	if ! $EXPLICIT_AGENTS || agent_enabled codex; then
		block "codex" "$(tilde "$CODEX_HOME_DIR") · ~/.agents"
		check_selected_agent codex
		setup_codex
	fi
	if agent_enabled copilot; then
		block "copilot" "$(tilde "$COPILOT_HOME_DIR") · memory on GitHub"
		check_selected_agent copilot
		setup_copilot
	fi
	if $EXPLICIT_AGENTS && [[ "$ACTIVE_AGENTS" == none ]]; then
		block "agents" "none selected"
		info "Choose with eng setup --agents claude,codex,copilot"
	fi
	block_end
}

workspace_steps() {
	load_workspace "$1"
	block "$WORKSPACE_NAME${REQUESTED_REPO:+/$REQUESTED_REPO}" "$(tilde "$WORKSPACE_DIR")"
	check_environment
	if [[ -n "$REQUESTED_REPO" ]]; then
		section "Claude memory"
		link_memory "$REQUESTED_REPO" "$WORKSPACE_DIR/$REQUESTED_REPO" "memory of $REQUESTED_REPO"
	else
		link_workspace_notes
		link_memories
		section "absolute paths"
		check_absolute_paths "$WORKSPACE_NOTES_DIR"
	fi
	process_repos
	section "context health"
	check_context_health
	block_end
}

# Workspaces in engramma whose folder is not on this computer yet.
report_absent_workspaces() {
	local notes_dir absent=()
	for notes_dir in "$ENGRAMMA_DIR"/workspaces/*/; do
		[[ -d "$notes_dir" ]] || continue
		load_workspace "$(basename "$notes_dir")"
		[[ -d "$WORKSPACE_DIR" ]] || absent+=("$WORKSPACE_NAME")
	done
	((${#absent[@]})) || return 0
	block "not yet on this computer" "" ""
	BLOCK_EXPANDED=true
	local name
	for name in "${absent[@]}"; do
		info "${BOLD}$name${RESET}  ${DIM}$ICON_ARROW eng sync $name${RESET}"
	done
	block_end
}

finish() {
	print_summary
	((PROBLEM_COUNT)) && exit 1
	exit 0
}

if [[ "$COMMAND" == status ]]; then
	status_summary
	exit 0
fi

if [[ "$COMMAND" == list ]]; then
	list_workspaces "${WORKSPACES[@]}"
	exit 0
fi

if [[ "$COMMAND" == tools ]]; then
	use_mise_tools
	tools_command "$TOOLS_INSTALL" "$TOOLS_GLOBAL" "${WORKSPACES[@]}"
	exit $?
fi

[[ "$COMMAND" == session-start ]] || start_log

case "$COMMAND" in
	session-start)
		if agent_enabled claude; then session_start_report; fi
		exit 0
		;;
	detach-all | uninstall)
		if [[ "$COMMAND" == uninstall ]]; then
			print_header "detach all --uninstall"
			block "installation" "recorded files"
			if has_other_saved_archive; then
				problem "select the active archive to uninstall Engramma"
				finish
			fi
			remove_recorded_installation
			((PROBLEM_COUNT == 0)) || finish
		else
			print_header "detach all"
		fi
		block "engramma" "command, skills, configuration"
		detach_skills
		detach_global
		for notes_dir in "$ENGRAMMA_DIR"/workspaces/*/; do
			[[ -d "$notes_dir" ]] || continue
			load_workspace "$(basename "$notes_dir")"
			block "$WORKSPACE_NAME" "$(tilde "$WORKSPACE_DIR")" "links"
			detach_workspace
		done
		block "engramma" "memory in the previous locations"
		detach_archive_memories
		block "engramma" "command and archive choice"
		if ((PROBLEM_COUNT == 0)) && ! has_other_saved_archive; then
			detach_session_start_hook
			detach_engramma_command
			if ((PROBLEM_COUNT == 0)) && [[ "$COMMAND" == uninstall && "$MODE" == run ]]; then
				forget_installation_receipts
			fi
			((PROBLEM_COUNT)) || forget_archive
		fi
		finish
		;;
	detach-global)
		print_header "detach global"
		block "global" "skills and configuration"
		detach_skills
		detach_global
		finish
		;;
	detach)
		load_workspace "${WORKSPACES[0]}"
		print_header "detach $WORKSPACE_NAME"
		block "$WORKSPACE_NAME" "$(tilde "$WORKSPACE_DIR")" "links"
		detach_workspace
		finish
		;;
esac

if [[ -n "$REQUESTED_AGENTS$REQUESTED_CLAUDE_MEMORY$REQUESTED_INTEGRATIONS" ]]; then
	print_header "$HEADER"
	if [[ -n "$REQUESTED_AGENTS$REQUESTED_CLAUDE_MEMORY" ]]; then apply_agent_request || finish; fi
	if [[ -n "$REQUESTED_INTEGRATIONS" ]]; then apply_integration_request || finish; fi
	if [[ "$MODE" == run ]]; then load_ssh_agent; pull_engramma; fi
else
	if [[ "$MODE" == run ]]; then load_ssh_agent; pull_engramma; fi
	print_header "$HEADER"
fi

ALL_WORKSPACES=false
if [[ "$COMMAND" != setup ]] && ((${#WORKSPACES[@]} == 0)); then
	ALL_WORKSPACES=true
	mapfile -t WORKSPACES < <(present_workspaces)
fi

if (( ${#WORKSPACES[@]} )); then
	for name in "${WORKSPACES[@]}"; do
		if ! is_workspace "$name"; then problem "$name: workspace missing after receiving the archive"; fi
	done
	block "destinations" ""
	validate_project_destinations "${WORKSPACES[@]}"
	block_end
	((PROBLEM_COUNT == 0)) || finish
fi

if [[ -n "$REQUESTED_PATH" ]]; then
	load_workspace "${WORKSPACES[0]}"
	remember_workspace_path || finish
fi

# The SSH servers of all the workspaces are probed together, in the background,
# while the workstation is checked.
if $NETWORK_CHECKS; then
	load_ssh_agent
	for name in "${WORKSPACES[@]}"; do
		load_workspace "$name"
		mapfile -t hosts < <(ssh_hosts_of_repos)
		prefetch_ssh "${hosts[@]}"
	done
fi
if [[ "$COMMAND" == sync ]]; then
	# Workspace tool checks can use versions already installed by mise.
	export MISE_AUTO_INSTALL=0 MISE_EXEC_AUTO_INSTALL=0
	start_repo_jobs "${WORKSPACES[@]}"
fi

# A check of named workspaces looks at them only; "eng check global" covers the computer.
if [[ "$COMMAND" == sync ]]; then
	report_project_sync
	use_mise_tools
elif [[ "$COMMAND" == setup ]] || $ALL_WORKSPACES; then
	setup_workstation
elif $REFRESH; then
	block "archive" "$(tilde "$ENGRAMMA_DIR")"
	report_engramma_updates
fi
[[ "$COMMAND" == setup ]] && finish

$ALL_WORKSPACES || EXPAND_BLOCKS=true
((${#WORKSPACES[@]})) && heading "WORKSPACE"
for name in "${WORKSPACES[@]}"; do
	workspace_steps "$name"
done
if [[ "$COMMAND" == sync ]]; then
	if [[ "$MODE" == run ]]; then
		save_and_send_archive "${WORKSPACES[@]}"
	else
		preview_memory_transfers "${WORKSPACES[@]}"
	fi
fi
$ALL_WORKSPACES && report_absent_workspaces
finish
