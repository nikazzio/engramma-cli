# shellcheck shell=bash

# Output model. Everything engramma prints belongs to a block (engramma itself,
# the workstation, Claude Code, Codex, each workspace). A block is buffered and
# printed when it ends, with one header line carrying its outcome: a block where
# everything is in place takes one line, with a count of what was checked. Inside
# a workspace each repo collects its own lines, and repos with the same outcome
# are printed together. While engramma works, the live zone at the bottom of the
# terminal says what it is doing.

# The python of the system, not the one a project selects with mise: engramma
# only needs the standard library.
# shellcheck disable=SC2034 # used by the other modules
PYTHON="$(command -v /usr/bin/python3 || command -v python3)"

# shellcheck source=theme.sh
source "$(dirname "${BASH_SOURCE[0]}")/theme.sh"

# Questions and the live zone need a terminal; colors also need NO_COLOR unset.
shopt -s extglob
HAS_TTY=false
IS_INTERACTIVE=false
[[ -t 1 ]] && HAS_TTY=true
if $HAS_TTY && ! $NON_INTERACTIVE; then IS_INTERACTIVE=true; fi
# Colors: --color, then ENGRAMMA_COLOR, then FORCE_COLOR or CLICOLOR_FORCE, then
# NO_COLOR, then color in eng config. --plain and --json mean never unless
# --color says otherwise; auto means only in a terminal.
# shellcheck disable=SC2153 # PLAIN is parsed before loading this module.
color_mode() {
	if [[ -n "${COLOR_FLAG:-}" ]]; then
		echo "$COLOR_FLAG"
	elif $PLAIN; then
		echo never
	elif [[ "${ENGRAMMA_COLOR:-}" =~ ${CONFIG_PATTERNS[color]} ]]; then
		echo "$ENGRAMMA_COLOR"
	elif [[ -n "${FORCE_COLOR:-}" && "$FORCE_COLOR" != 0 ]] || [[ -n "${CLICOLOR_FORCE:-}" && "$CLICOLOR_FORCE" != 0 ]]; then
		echo always
	elif [[ -n "${NO_COLOR:-}" ]]; then
		echo never
	else
		config_value color
	fi
}
case "$(color_mode)" in
	always) load_theme ;;
	never) no_colors ;;
	*) if [[ -t 1 && "${TERM:-dumb}" != dumb ]]; then load_theme; else no_colors; fi ;;
esac
# shellcheck source=icons.sh
source "$(dirname "${BASH_SOURCE[0]}")/icons.sh"
load_icons "$(config_value icons)"

# The outcome of a line is a label of the same width on its right, in the color
# of the outcome: the eye reads one column. OK is what was already in place,
# DONE what this run has just done. A line carries it after BADGE_MARK
# (DOTS_MARK for a dotted leader), and put aligns it to OUTPUT_WIDTH.
BADGE_MARK=$'\x1d' DOTS_MARK=$'\x1c'
BADGE_WIDTH=8
declare -A BADGES=(
	[ok]="${DONE}[ DONE ]${RESET}" [fine]="${GREEN}[  OK  ]${RESET}" [info]="${BLUE}[ INFO ]${RESET}"
	[dry]="${CYAN}[ DRY  ]${RESET}" [skip]="${YELLOW}[ SKIP ]${RESET}" [warn]="${YELLOW}[ WARN ]${RESET}"
	[err]="${RED}[ FAIL ]${RESET}"
)

declare -A VERBOSE_BADGES=()
for _badge in "${!BADGES[@]}"; do VERBOSE_BADGES[$_badge]="${BADGES[$_badge]}"; done
unset _badge

# Labels at the edge of the terminal, but not further than a comfortable line;
# outside a terminal at 80 columns.
output_width() {
	local width=80
	# One column free: a line as wide as the terminal wraps in some of them.
	$HAS_TTY && width=$(($(terminal_width) - 1))
	local maximum
	maximum="$(config_value width)"
	((width > maximum)) && width=$maximum
	OUTPUT_WIDTH=$width
}

PROBLEM_COUNT=0
NEXT_STEPS=()
# What the summary lists, one entry per message: kind (problem, local, warning),
# where (block, or workspace/repo), text, and the command that fixes it.
NOTES=()
LAST_NOTE=-1
# Blocks print only their header line unless something was done or must be
# fixed; EXPAND_BLOCKS (a workspace named on the command line) shows them whole.
EXPAND_BLOCKS=false
VERBOSE=false
[[ -n "${ENGRAMMA_VERBOSE:-}" || "$(config_value density)" == detailed ]] && VERBOSE=true

# Outcome levels, from the best to the worst.
LEVEL_FINE=0 LEVEL_DONE=1 LEVEL_INFO=2 LEVEL_DRY=3 LEVEL_WARN=4 LEVEL_ERROR=5
LEVEL_BADGES=(fine ok info dry warn err)

# The standard output marks an outcome with one colored icon; --verbose keeps
# the labelled badges. Called again after the options are read.
use_output_style() {
	local key
	if $VERBOSE; then
		BADGE_WIDTH=8
		for key in "${!VERBOSE_BADGES[@]}"; do BADGES[$key]="${VERBOSE_BADGES[$key]}"; done
	else
		BADGE_WIDTH=1
		BADGES[ok]="${DONE}$ICON_DONE${RESET}"
		BADGES[fine]="${GREEN}$ICON_OK${RESET}"
		BADGES[info]="${BLUE}$ICON_INFO${RESET}"
		BADGES[dry]="${CYAN}$ICON_DRY${RESET}"
		BADGES[skip]="${YELLOW}$ICON_SKIP${RESET}"
		BADGES[warn]="${YELLOW}$ICON_WARN${RESET}"
		BADGES[err]="${RED}$ICON_ERR${RESET}"
	fi
}
use_output_style

tilde() {
	echo "${1/#$HOME/\~}"
}

# ── live zone ─────────────────────────────────────────────────────────────────

# In a terminal with colors the bottom of the screen is a zone redrawn by a
# background process, under a rule in the colors of the logo: a status line (spinner, what engramma is doing, progress,
# elapsed time) and the last lines of output. The final lines scroll above it.
# While the zone is active that process is the only one writing to the terminal:
# put appends to a queue it prints from, so nothing can interleave. Elsewhere
# (pipe, hook, CI, NO_COLOR) every line is printed as it comes, without codes.
LIVE=false
if [[ -t 1 && -z "${NO_COLOR:-}" && "${TERM:-dumb}" != dumb && -z "${CI:-}" && "$(config_value progress)" == live ]] && ! $PLAIN; then
	LIVE=true
fi
LIVE_DIR=""
LIVE_PID=""
LIVE_QUEUE_FD=""
TRAIL_LINES=5

start_activity() {
	$LIVE && [[ -z "$LIVE_PID" ]] || return 0
	if [[ -z "$LIVE_DIR" ]]; then
		LIVE_DIR="$(mktemp -d)"
		: >"$LIVE_DIR/queue"
		: >"$LIVE_DIR/trail"
		exec {LIVE_QUEUE_FD}>>"$LIVE_DIR/queue"
	fi
	touch "$LIVE_DIR/running"
	render_live &
	LIVE_PID=$!
}

# Stops the zone after it has printed every queued line, and erases it.
stop_activity() {
	[[ -n "$LIVE_PID" ]] || return 0
	rm -f "$LIVE_DIR/running"
	# A trapped signal (SIGWINCH on a resize) ends wait early: wait again until
	# the zone has printed its last lines.
	while kill -0 "$LIVE_PID" 2>/dev/null; do
		wait "$LIVE_PID" 2>/dev/null
	done
	LIVE_PID=""
	: >"$LIVE_DIR/queue"
	: >"$LIVE_DIR/trail"
}

# What engramma is doing now, on the status line of the zone.
activity() {
	[[ -n "$LIVE_DIR" ]] || return 0
	if [[ -n "${JOB_ID:-}" ]]; then
		trail_line "$*"
	else
		printf '%s' "$*" >"$LIVE_DIR/activity"
	fi
	return 0
}

# A line for the zone, among the last ones shown under the status line.
trail_line() {
	[[ -n "$LIVE_DIR" ]] && printf '%s\n' "${1%%["$BADGE_MARK$DOTS_MARK"]*}" >>"$LIVE_DIR/trail"
	return 0
}

# The progress on the status line: the folder where every finished job leaves a
# .done file, how many jobs there are and what they are ("repo").
live_progress() {
	[[ -n "$LIVE_DIR" ]] && printf '%s %s %s' "$1" "$2" "$3" >"$LIVE_DIR/progress"
	return 0
}

# Prints one line: through the zone when it is active, directly otherwise.
# Prints a count with its noun, adding "s" unless the count is 1: plural 2 commit.
plural() {
	if (($1 == 1)); then printf '%s %s' "$1" "$2"; else printf '%s %ss' "$1" "$2"; fi
}

put() {
	local text="$1"
	log_line "$text"
	[[ "$text" == *["$BADGE_MARK$DOTS_MARK"]* ]] && align_badge text
	screen_line "$text"
}

screen_line() {
	if [[ -n "$LIVE_PID" ]]; then
		printf '%s\n' "$1" >&"$LIVE_QUEUE_FD"
	else
		printf '%s\n' "$1"
	fi
}

# Moves the label of the line in the variable $1 to the right edge. In a terminal
# a line too long for the label goes on below, under its indentation (and rail).
align_badge() {
	local -n aligned="$1"
	local marks="$BADGE_MARK$DOTS_MARK"
	local left="${aligned%%["$marks"]*}" badge="${aligned#*["$marks"]}"
	local leader="${aligned:${#left}:1}" plain fill indent="" rest="" piece
	local room=$((OUTPUT_WIDTH - BADGE_WIDTH - 2))
	strip_colors plain "$left"
	# Outside a terminal a long line stays whole, easier to search.
	if ((${#plain} > room)) && ! $HAS_TTY; then
		aligned="$left  $badge"
		return
	fi
	if ((${#plain} > room)); then
		indent="${plain%%[^ │├└─]*}"
		indent="${indent//├/│}" indent="${indent//[└─]/ }"
		indent="${RULE}$indent${RESET}  "
		split_visible "$left" "$room"
		left="$SPLIT_HEAD" rest="$SPLIT_TAIL"
		strip_colors plain "$left"
		leader="$BADGE_MARK"
	fi
	if [[ "$leader" == "$DOTS_MARK" ]]; then
		printf -v fill '%*s' $((OUTPUT_WIDTH - ${#plain} - BADGE_WIDTH - 2)) ''
		fill=" ${RULE}${fill// /·}${RESET} "
	else
		printf -v fill '%*s' $((OUTPUT_WIDTH - ${#plain} - BADGE_WIDTH)) ''
	fi
	aligned="$left$fill$badge"
	strip_colors piece "$indent"
	while [[ -n "${rest:-}" ]]; do
		split_visible "$rest" $((OUTPUT_WIDTH - ${#piece}))
		aligned+=$'\n'"$indent$SPLIT_HEAD"
		rest="$SPLIT_TAIL"
	done
}

# Sets the variable $1 to the text $2 without its color codes. A loop and not
# ${2//$'\e'\[*([0-9;])m/}: that pattern slows down with the number of codes,
# 0.6 s for a line of the logo with a color per character.
strip_colors() {
	local -n stripped="$1"
	local rest="$2" params
	stripped=""
	while [[ "$rest" == *$'\e['* ]]; do
		stripped+="${rest%%$'\e['*}"
		rest="${rest#*$'\e['}"
		params="${rest%%[!0-9;]*}"
		if [[ "${rest:${#params}:1}" == m ]]; then
			rest="${rest:${#params}+1}"
		else
			stripped+=$'\e['
		fi
	done
	stripped+="$rest"
}

# Cuts a colored text after at most $2 visible characters, at a space when there is
# one in the second half: SPLIT_HEAD and SPLIT_TAIL, which starts again with the
# color in use at the cut.
split_visible() {
	local text="$1" width="$2" index=0 visible=0 color="" sequence
	local space=-1 space_color=""
	while ((index < ${#text})); do
		if [[ "${text:index:1}" == $'\e' ]]; then
			sequence="${text:index}"
			sequence="${sequence%%m*}m"
			if [[ "$sequence" == $'\e[0m' ]]; then color=""; else color+="$sequence"; fi
			index=$((index + ${#sequence}))
			continue
		fi
		((visible == width)) && break
		if [[ "${text:index:1}" == " " ]] && ((visible > width / 2)); then
			space=$index space_color="$color"
		fi
		visible=$((visible + 1))
		index=$((index + 1))
	done
	if ((index >= ${#text})); then
		SPLIT_HEAD="$text" SPLIT_TAIL=""
	elif ((space > 0)); then
		SPLIT_HEAD="${text:0:space}$RESET" SPLIT_TAIL="$space_color${text:space+1}"
	else
		SPLIT_HEAD="${text:0:index}$RESET" SPLIT_TAIL="$color${text:index}"
	fi
}

terminal_height() {
	local height
	height="$({ tput lines 2>/dev/tty </dev/null; } 2>/dev/null)"
	[[ "$height" =~ ^[0-9]+$ ]] && ((height > 5)) || height=24
	echo "$height"
}

# Before the header: what is on the screen goes up into the scrollback, and the
# header starts at the first row.
clear_for_header() {
	$LIVE || return 0
	local rows newlines
	rows="$(terminal_height)"
	printf -v newlines '%*s' "$rows" ''
	printf '%s\e[H' "${newlines// /$'\n'}"
}

terminal_width() {
	local width
	width="$({ tput cols 2>/dev/tty </dev/null; } 2>/dev/null)"
	[[ "$width" =~ ^[0-9]+$ ]] && ((width > 20)) || width=80
	echo "$width"
}

# Sets the variable $1 to the time in $2 seconds: "42s", "1m 05s".
elapsed_label() {
	if (($2 < 60)); then
		printf -v "$1" '%ds' "$2"
	else
		printf -v "$1" '%dm %02ds' $(($2 / 60)) $(($2 % 60))
	fi
}

# Sets the variable $1 to a line of the zone: without colors and tabs, cut to the
# width $3 so it never wraps (a wrapped line would shift every redraw).
declare -A FIT_CACHE=()
fit_line() {
	local text fit_key
	strip_colors text "$2"
	text="${text##*$'\r'}"
	text="${text//$'\t'/  }"
	if (($3 < 1)); then
		text=""
	elif [[ "$text" == *[^[:print:]]* || "$text" == *[^\ -ɏ‐-⋿─-◿✀-➿]* ]]; then
		fit_key="$3:$text"
		if [[ ! -v 'FIT_CACHE[$fit_key]' ]]; then
			((${#FIT_CACHE[@]} < 64)) || FIT_CACHE=()
			# shellcheck disable=SC2153 # LIB_DIR is the program's library directory.
			FIT_CACHE[$fit_key]="$("$PYTHON" "$LIB_DIR/terminal_text.py" "$3" "$text")"
		fi
		text="${FIT_CACHE[$fit_key]}"
	elif ((${#text} > $3)); then
		text="${text:0:$3-1}…"
	fi
	printf -v "$1" '%s' "$text"
}

# Sets the variable $1 to a rule $2 columns wide in the brand gradient, one
# escape sequence per color.
brand_rule() {
	local width="$2" stops=${#THEME_BRAND[@]} column stop last=-1 line="" color
	for ((column = 0; column < width; column++)); do
		stop=$((stops ? column * stops / width : -1))
		if ((stop != last && stop >= 0)); then
			theme_color color "${THEME_BRAND[stop]}"
			line+="$color"
			last=$stop
		fi
		line+="─"
	done
	printf -v "$1" '%s' "$line$RESET"
}

# The loop of the background process that draws the zone. Ctrl+C is left to the
# main process, which stops the zone and restores the cursor.
render_live() {
	trap '' INT
	trap 'width="$(terminal_width)"' WINCH
	shopt -s nullglob
	local width frames='⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏' frame=0 drawn=0 running line pending="" queue trail_fd
	local filled bar_full="━━━━━━━━" bar_empty="────────"
	if [[ "$ICON_SET" == ascii ]]; then frames='-|/-'; bar_full="########"; bar_empty="--------"; fi
	local remote_file remote_since remote_name oldest waiting
	local native_progress=false percentage last_percentage=-1
	[[ -n "${WT_SESSION:-}" || "${TERM_PROGRAM:-}" == ghostty || "${TERM:-}" == xterm-ghostty ]] && native_progress=true
	local trail=() text fitted out zone dir total noun done_files suffix elapsed separator separator_width=0
	width="$(terminal_width)"
	exec {queue}<"$LIVE_DIR/queue" {trail_fd}<"$LIVE_DIR/trail"
	printf '\e[?25l'
	while :; do
		running=true
		[[ -e "$LIVE_DIR/running" ]] && kill -0 "$$" 2>/dev/null || running=false
		out=""
		while IFS= read -r -u "$queue" line; do
			out+="$pending$line"$'\n'
			pending=""
		done
		pending+="$line"
		while IFS= read -r -u "$trail_fd" line; do
			trail+=("$line")
		done
		((${#trail[@]} > TRAIL_LINES)) && trail=("${trail[@]: -TRAIL_LINES}")
		# Back to the first line of the zone, then erase down to the end.
		zone=$'\r'
		((drawn > 1)) && zone+=$'\e['"$((drawn - 1))A"
		zone+=$'\e[J'"$out"
		drawn=0
		if $running; then
			suffix=""
			if [[ -f "$LIVE_DIR/progress" ]]; then
				read -r dir total noun <"$LIVE_DIR/progress"
				done_files=("$dir"/*.done)
				if ((width >= 60)) && [[ "$total" =~ ^[1-9][0-9]*$ ]]; then
					filled=$((8 * ${#done_files[@]} / total))
					suffix+=" ${bar_full:0:filled}${bar_empty:filled}"
				fi
				suffix+=" · ${#done_files[@]}/$total $noun"
				if $native_progress && [[ "$total" =~ ^[1-9][0-9]*$ ]]; then
					percentage=$((100 * ${#done_files[@]} / total))
					if ((percentage != last_percentage)); then
						printf '\e]9;4;1;%d\a' "$percentage"
						last_percentage=$percentage
					fi
				fi
			fi
			elapsed_label elapsed "$SECONDS"
			suffix+=" · $elapsed"
			text=""
			[[ -f "$LIVE_DIR/activity" ]] && IFS= read -r text <"$LIVE_DIR/activity"
			oldest=0 waiting=""
			for remote_file in "$LIVE_DIR"/remote-[0-9]*; do
				[[ "$remote_file" != *.tmp ]] || continue
				{ IFS=$'\t' read -r remote_since remote_name <"$remote_file"; } 2>/dev/null || continue
				[[ "$remote_since" =~ ^[0-9]+$ ]] || continue
				if ((oldest == 0 || remote_since < oldest)); then oldest=$remote_since waiting=$remote_name; fi
			done
			if [[ -n "$waiting" ]]; then
				text="$waiting · waiting for remote"
				suffix=" · $((EPOCHSECONDS - oldest))s${suffix% · *}"
			fi
			if [[ -f "$LIVE_DIR/courier" ]]; then
				local steps=("(>v>)[=]" "(^v^)[=]" "(>v>)[=]")
				text="${steps[frame / 3 % 3]}  Sending archive"
				suffix=" · $elapsed"
			fi
			fit_line fitted "$text" $((width - 5 - ${#suffix}))
			if ((separator_width != width)); then
				brand_rule separator $((width - 1))
				separator_width=$width
			fi
			zone+="$separator"$'\n'"  $CYAN${frames:frame++%${#frames}:1}$RESET $TEXT$fitted$RESET$DIM$suffix$RESET"
			drawn=2
			for line in "${trail[@]}"; do
				fit_line fitted "$line" $((width - 7))
				zone+=$'\n'"    $RULE│$RESET $DIM$fitted$RESET"
				drawn=$((drawn + 1))
			done
		fi
		printf '%s' "$zone"
		$running || break
		sleep 0.08
	done
	((last_percentage < 0)) || printf '\e]9;4;0;0\a'
	printf '\e[?25h'
}

output_width
$HAS_TTY && trap output_width WINCH

# ── log ───────────────────────────────────────────────────────────────────────

# Every run leaves a full log: all the lines, also the ones hidden without -v, and
# what git, claude and codex wrote on stderr. The last LOG_KEEP are kept
# (the "logs_keep" setting).
LOG_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/engramma/logs"
LOG_KEEP="$(config_value logs_keep)"
LOG_FILE=""
LOG_FD=""

# A restart after the pull of engramma keeps writing the same log.
start_log() {
	LOG_FILE="${ENGRAMMA_LOG_FILE:-}"
	if [[ "$LOG_FILE" == /dev/null ]]; then LOG_FILE=""; return 0; fi
	if [[ -z "$LOG_FILE" ]]; then
		mkdir -p "$LOG_DIR" || return 0
		LOG_FILE="$LOG_DIR/$(date +%Y-%m-%d-%H%M%S).log"
		if ! (umask 077; set -o noclobber; : >"$LOG_FILE") 2>/dev/null; then
			LOG_FILE="${LOG_FILE%.log}-$$.log"
			(umask 077; set -o noclobber; : >"$LOG_FILE") 2>/dev/null || { LOG_FILE=""; return 0; }
		fi
		export ENGRAMMA_LOG_FILE="$LOG_FILE"
		local old
		while IFS= read -r -d '' old; do
			rm -f -- "$old"
		done < <(logs_newest_first | tail -z -n "+$((LOG_KEEP + 1))")
	fi
	exec {LOG_FD}>>"$LOG_FILE" || LOG_FD=""
}

logs_newest_first() {
	LC_ALL=C find "$LOG_DIR" -maxdepth 1 -type f -name '*.log' -printf '%T@\t%p\0' 2>/dev/null |
		LC_ALL=C sort -z -nr | cut -z -f2-
}

# A hint or diagnostic can be repeated in a block and in the final summary.
# Omit its literal value before terminal line wrapping splits it into pieces.
PRIVATE_LOG_VALUES=()
# Kept longest first: a shorter value replaced first could leave the rest of a
# longer one, such as the arguments after "curl … | bash", in the log.
keep_off_log() {
	local value index
	for value in "$@"; do
		[[ -n "$value" ]] || continue
		for ((index = 0; index < ${#PRIVATE_LOG_VALUES[@]}; index++)); do
			((${#value} > ${#PRIVATE_LOG_VALUES[index]})) && break
		done
		PRIVATE_LOG_VALUES=("${PRIVATE_LOG_VALUES[@]:0:index}" "$value" "${PRIVATE_LOG_VALUES[@]:index}")
	done
}

log_line() {
	[[ -n "$LOG_FD" ]] || return 0
	local text="$1" value
	for value in "${PRIVATE_LOG_VALUES[@]}"; do
		text="${text//"$value"/[omitted]}"
	done
	while [[ "$text" =~ [a-zA-Z]+://[^[:space:][:cntrl:]]+ ]]; do
		text="${text//"${BASH_REMATCH[0]}"/[url]}"
	done
	[[ "$text" == *["$BADGE_MARK$DOTS_MARK"]* ]] && align_badge text
	printf '%s\n' "$text" >&"$LOG_FD"
}

# Raw tool output belongs only in the live terminal.
show_tool_output() {
	local line
	while IFS= read -r line; do
		[[ -n "${line//[[:space:]]/}" ]] || continue
		# Without the live zone (--plain, NO_COLOR, a pipe) the line is printed.
		if [[ -n "$LIVE_DIR" ]]; then
			trail_line "$line"
		else
			screen_line "     $line"
		fi
	done <<<"$1"
}

tool_failure() {
	local detail
	show_tool_output "$2"
	detail="$(grep -vE '^(WARNING|[[:space:]]*$)' <<<"$2" | tail -n 1)"
	keep_off_log "$detail"
	problem "$1${detail:+: $DIM$detail$RESET}"
}

# The log is written with the colors of the screen: they are removed at the end.
finish_log() {
	[[ -n "$LOG_FD" ]] || return 0
	exec {LOG_FD}>&-
	LOG_FD=""
	sed -i 's/\x1b\[[0-9;]*m//g' "$LOG_FILE" 2>/dev/null
}

# Ctrl+C or the end of the run: the zone is stopped and the cursor comes back.
# ── --json ─────────────────────────────────────────────────────────────────────
# With --json the results are collected and printed once, as JSON, on file
# descriptor 3 (the original stdout) when the command exits.

JSON_OUTPUT="${JSON_OUTPUT:-false}"
JSON_READY=false
JSON_RESULTS=() JSON_REPOS=()
declare -A JSON_NOTE_RESULTS=()

json_clean() {
	local -n cleaned="$1"
	strip_colors cleaned "$2"
	cleaned="${cleaned//[$'\x1d\x1e\x1f']/ }"
}

json_result() {
	$JSON_OUTPUT || return 0
	local message
	json_clean message "$2"
	JSON_RESULTS+=("$BLOCK_TITLE"$'\x1f'"$BLOCK_DETAIL"$'\x1f'"$REPO_NAME"$'\x1f'"$1"$'\x1f'"$message")
}

json_repo() {
	$JSON_OUTPUT || return 0
	local message
	json_clean message "$2"
	JSON_REPOS+=("$BLOCK_TITLE"$'\x1f'"$REPO_NAME"$'\x1f'"$1"$'\x1f'"$message")
}

# The outcome of a repo with the words used for the other results.
json_repo_status() {
	case "$1" in
		ok) echo "done" ;;
		dry) echo planned ;;
		skip) echo skipped ;;
		warn) echo warning ;;
		err) echo error ;;
		*) echo "$1" ;;
	esac
}

json_emit() {
	$JSON_READY || return 0
	JSON_READY=false
	{
		printf '%s\x1d%s\x1d' "$1" "$PROBLEM_COUNT"
		((${#JSON_RESULTS[@]})) && printf '%s\x1e' "${JSON_RESULTS[@]}"
		printf '\x1d'
		((${#JSON_REPOS[@]})) && printf '%s\x1e' "${JSON_REPOS[@]}"
	} | python3 "$LIB_DIR/json_report.py" check >&3
}

cleanup_output() {
	json_emit "$?"
	stop_activity
	declare -F stop_repo_jobs >/dev/null && stop_repo_jobs
	finish_log
	[[ -n "$LIVE_DIR" ]] && rm -rf "$LIVE_DIR"
	[[ -n "${SSH_PROBE_DIR:-}" ]] && rm -rf "$SSH_PROBE_DIR"
	[[ -n "$LIVE_DIR" ]] && printf '\e[?25h'
	return 0
}

trap cleanup_output EXIT
trap 'cleanup_output; trap - EXIT; exit 130' INT
trap 'cleanup_output; trap - EXIT; exit 143' TERM
trap 'cleanup_output; trap - EXIT; exit 129' HUP

# ── blocks ────────────────────────────────────────────────────────────────────

BLOCK_OPEN=false
BLOCK_FLUSHED=false
BLOCK_TITLE="" BLOCK_DETAIL="" BLOCK_NOUN=""
BLOCK_LINES=() BLOCK_HIDDEN=()
BLOCK_LEVEL=0 BLOCK_FINE=0 BLOCK_ISSUES=0 BLOCK_WARNINGS=0 BLOCK_CHANGES=0
BLOCK_EXPANDED=false
GROUP_TITLE="" GROUP_SHOWN=false
REPO_NAME="" REPO_STATUS="" REPO_MESSAGE="" REPO_LEVEL=0
REPO_LINES=()
REPO_KEYS=() REPO_NAMES=() REPO_BODIES=()

# Starts a block: a title, a detail in grey, and the noun for the count shown when
# everything is in place, in the singular ("program" prints "12 programs").
block() {
	block_end
	BLOCK_OPEN=true BLOCK_FLUSHED=false
	BLOCK_TITLE="$1" BLOCK_DETAIL="${2:-}" BLOCK_NOUN="${3:-check}"
	BLOCK_LINES=() BLOCK_HIDDEN=() BLOCK_LEVEL=0 BLOCK_FINE=0 BLOCK_ISSUES=0 BLOCK_WARNINGS=0 BLOCK_CHANGES=0
	BLOCK_EXPANDED=$EXPAND_BLOCKS
	GROUP_TITLE="" GROUP_SHOWN=false
	REPO_KEYS=() REPO_NAMES=() REPO_BODIES=()
	activity "$1"
}

# A titled group of lines inside the block, printed only if it has any.
section() {
	repo_end
	GROUP_TITLE="$1" GROUP_SHOWN=false
	$BLOCK_OPEN || block "$1"
	activity "$BLOCK_TITLE › $1"
}

# Where this run changed something, "<block>" or "<block>/<repo>", in order.
CHANGED_PLACES=()

mark_changed() {
	[[ " ${CHANGED_PLACES[*]} " == *" $1 "* ]] || CHANGED_PLACES+=("$1")
}

raise_level() {
	((${1} == LEVEL_DONE || ${1} == LEVEL_INFO || ${1} == LEVEL_DRY)) && BLOCK_CHANGES=$((BLOCK_CHANGES + 1))
	((${1} == LEVEL_DONE)) && mark_changed "$BLOCK_TITLE${REPO_NAME:+/$REPO_NAME}"
	((${1} > BLOCK_LEVEL)) && BLOCK_LEVEL=$1
	[[ -n "$REPO_NAME" ]] && ((${1} > REPO_LEVEL)) && REPO_LEVEL=$1
	return 0
}

# Adds a line to the repo, to the block, or prints it when nothing is buffered.
say() {
	local text="$1"
	trail_line "$text"
	if $BLOCK_FLUSHED; then
		put "        $text"
	elif [[ -n "$REPO_NAME" ]]; then
		REPO_LINES+=("$text")
	elif $BLOCK_OPEN; then
		if [[ -n "$GROUP_TITLE" ]] && ! $GROUP_SHOWN; then
			BLOCK_LINES+=("${DIM}$GROUP_TITLE${RESET}")
			GROUP_SHOWN=true
		fi
		BLOCK_LINES+=("  $text")
	else
		put "     $text"
	fi
	return 0
}

line() {
	local level="$1" kind="$2" status
	shift 2
	raise_level "$level"
	if $JSON_OUTPUT; then
		case "$kind" in
			ok) status="done" ;;
			dry) status=planned ;;
			skip) status=skipped ;;
			warn) status="${NOTE_KIND:-warning}" ;;
			err) status=error ;;
			*) status="$kind" ;;
		esac
		json_result "$status" "$*"
	fi
	say "$*$BADGE_MARK${BADGES[$kind]}"
}

ok() { line "$LEVEL_DONE" ok "$@"; }
info() { line "$LEVEL_INFO" info "$@"; }
would() { line "$LEVEL_DRY" dry "$@"; }
skip() {
	line "$LEVEL_WARN" skip "$@"
	note warning "$*" result
}
warn() {
	BLOCK_WARNINGS=$((BLOCK_WARNINGS + 1))
	line "$LEVEL_WARN" warn "$@"
	note "${NOTE_KIND:-warning}" "$*" result
}
fail() {
	BLOCK_ISSUES=$((BLOCK_ISSUES + 1))
	line "$LEVEL_ERROR" err "$@"
	note problem "$*" result
}

# Work that exists only on this computer (uncommitted files, unpushed branches):
# a warning, listed apart in the summary.
local_work() {
	NOTE_KIND=local warn "$@"
}

# Remembers a message for the summary, with where it comes from.
note() {
	NOTES+=("$1"$'\t'"$BLOCK_TITLE${REPO_NAME:+/$REPO_NAME}"$'\t'"$2"$'\t')
	LAST_NOTE=$((${#NOTES[@]} - 1))
	if $JSON_OUTPUT && [[ "${3:-}" == result ]]; then
		JSON_NOTE_RESULTS[$LAST_NOTE]=$((${#JSON_RESULTS[@]} - 1))
	fi
}

# Something already in place: counted, and shown only with --verbose.
fine() {
	BLOCK_FINE=$((BLOCK_FINE + 1))
	json_result fine "$*"
	if $VERBOSE; then
		say "${DIM}$*${RESET}$BADGE_MARK${BADGES[fine]}"
	else
		trail_line "$*"
		if $BLOCK_OPEN && ! $BLOCK_FLUSHED; then
			BLOCK_HIDDEN+=("$*")
		else
			log_line "     $*  [  OK  ]"
		fi
	fi
	return 0
}

# Something to fix: counted in the outcome and in the exit status.
problem() {
	PROBLEM_COUNT=$((PROBLEM_COUNT + 1))
	BLOCK_ISSUES=$((BLOCK_ISSUES + 1))
	BLOCK_WARNINGS=$((BLOCK_WARNINGS - 1))
	NOTE_KIND=problem warn "$@"
}

# ── repos inside a workspace ──────────────────────────────────────────────────

repo_begin() {
	repo_end
	GROUP_TITLE=""
	REPO_NAME="$1" REPO_STATUS="fine" REPO_MESSAGE="" REPO_LINES=() REPO_LEVEL=0
	activity "$BLOCK_TITLE › $1"
	$BLOCK_FLUSHED && put "   ${RULE}├─${RESET} ${TEXT}$1${RESET}"
	return 0
}

# The one-line outcome of the repo: fine, ok, dry, skip, warn or err.
repo_status() {
	REPO_STATUS="$1" REPO_MESSAGE="$2"
	case "$1" in
		err) raise_level "$LEVEL_ERROR" ;;
		warn | skip) raise_level "$LEVEL_WARN" ;;
		dry) raise_level "$LEVEL_DRY" ;;
		ok) raise_level "$LEVEL_DONE" ;;
	esac
}

repo_end() {
	[[ -n "$REPO_NAME" ]] || return 0
	if $BLOCK_FLUSHED; then
		! $JSON_OUTPUT || json_repo "$(json_repo_status "$REPO_STATUS")" "$REPO_MESSAGE"
		put "        ${DIM}$REPO_MESSAGE${RESET}$BADGE_MARK${BADGES[$REPO_STATUS]}"
		REPO_NAME=""
		return 0
	fi
	# The lines can be worse than the outcome: the icon follows the worst.
	if [[ "$REPO_STATUS" == fine || "$REPO_STATUS" == ok ]]; then
		if ((REPO_LEVEL >= LEVEL_WARN)); then
			REPO_STATUS=warn
		elif ((REPO_LEVEL == LEVEL_DRY)); then
			REPO_STATUS=dry
		fi
	fi
	! $JSON_OUTPUT || json_repo "$(json_repo_status "$REPO_STATUS")" "$REPO_MESSAGE"
	[[ "$REPO_STATUS" != ok ]] || mark_changed "$BLOCK_TITLE/$REPO_NAME"
	local body="$REPO_STATUS"$'\x1f'"$REPO_MESSAGE" index
	((${#REPO_LINES[@]})) && body+=$'\x1f'"$(printf '%s\x1e' "${REPO_LINES[@]}")"
	for index in "${!REPO_BODIES[@]}"; do
		if [[ "${REPO_BODIES[index]}" == "$body" ]]; then
			REPO_NAMES[index]+=" $REPO_NAME"
			REPO_NAME=""
			return 0
		fi
	done
	REPO_BODIES+=("$body")
	REPO_NAMES+=("$REPO_NAME")
	REPO_NAME=""
}

# "a, b, c": every name of a group, one line of at most 46 characters each.
# A line that continues on the next one ends with a comma.
name_lines() {
	local text="" width=0 name
	for name in "$@"; do
		if ((width && width + 2 + ${#name} > 46)); then
			echo "$text${RESET}${DIM},${RESET}"
			text="" width=0
		fi
		((width)) && text+="${RESET}${DIM}, ${RESET}${TEXT}" && width=$((width + 2))
		text+="$name"
		width=$((width + ${#name}))
	done
	echo "$text"
}

# Every name of a group on one line.
name_list() {
	local text="" name
	for name in "$@"; do
		text+="${text:+${RESET}${DIM}, ${RESET}${TEXT}}$name"
	done
	echo "$text"
}

# Renders the repos as a tree, one branch per group of repos with the same outcome.
render_repos() {
	local count=${#REPO_BODIES[@]} index status message rest names branch rail detail
	local listed plain column=0 lines=() line
	((count)) || return 0
	# The messages start in one column, after the longest line of names.
	for index in "${!REPO_NAMES[@]}"; do
		read -ra names <<<"${REPO_NAMES[index]}"
		mapfile -t lines < <(name_lines "${names[@]}")
		for line in "${lines[@]}"; do
			strip_colors plain "$line"
			((${#plain} > column)) && column=${#plain}
		done
	done
	BLOCK_LINES+=("${DIM}repo${RESET}")
	for index in "${!REPO_BODIES[@]}"; do
		IFS=$'\x1f' read -r status message rest <<<"${REPO_BODIES[index]}"
		read -ra names <<<"${REPO_NAMES[index]}"
		if ((index == count - 1)); then
			branch="└─" rail="   "
		else
			branch="├─" rail="${RULE}│${RESET}  "
		fi
		mapfile -t lines < <(name_lines "${names[@]}")
		listed="${lines[0]}"
		strip_colors plain "$listed"
		printf -v plain '%*s' $((column - ${#plain})) ''
		BLOCK_LINES+=("${RULE}$branch${RESET} ${TEXT}$listed${RESET}$plain  ${DIM}$message${RESET}$BADGE_MARK${BADGES[$status]}")
		for line in "${lines[@]:1}"; do
			BLOCK_LINES+=("$rail${TEXT}$line${RESET}")
		done
		[[ -n "$rest" ]] || continue
		while IFS= read -r -d $'\x1e' detail; do
			BLOCK_LINES+=("$rail  $detail")
		done <<<"$rest"
	done
}

# The standard header of a block: the icon of its outcome, the title in a column,
# the outcome, then the detail in grey.
TITLE_COLUMN=14

block_header() {
	local outcome="$1" pad=""
	if $VERBOSE; then
		put ""
		put " ${TITLE}$BLOCK_TITLE${RESET}${BLOCK_DETAIL:+  ${FILE}$BLOCK_DETAIL${RESET}}${outcome:+  ${RULE}·${RESET} $outcome}$DOTS_MARK${BADGES[${LEVEL_BADGES[BLOCK_LEVEL]}]}"
		return
	fi
	((${#BLOCK_TITLE} < TITLE_COLUMN)) && printf -v pad '%*s' $((TITLE_COLUMN - ${#BLOCK_TITLE})) ''
	put ""
	put " ${BADGES[${LEVEL_BADGES[BLOCK_LEVEL]}]} ${TITLE}$BLOCK_TITLE${RESET}$pad ${outcome}${BLOCK_DETAIL:+  ${FILE}$BLOCK_DETAIL${RESET}}"
}

block_outcome() {
	local warnings=""
	((BLOCK_WARNINGS == 1)) && warnings="1 warning"
	((BLOCK_WARNINGS > 1)) && warnings="$BLOCK_WARNINGS warnings"
	if ((BLOCK_ISSUES)); then
		echo "${YELLOW}$BLOCK_ISSUES to fix${RESET}${warnings:+ ${DIM}· $warnings${RESET}}"
	elif [[ -n "$warnings" ]]; then
		echo "${DIM}$warnings${RESET}"
	elif ((BLOCK_LEVEL == LEVEL_FINE)); then
		((BLOCK_FINE)) && echo "${DIM}$(plural "$BLOCK_FINE" "$BLOCK_NOUN") ok${RESET}" || echo "${DIM}ok${RESET}"
	fi
}

# Moves the repos seen so far into the lines of the block, as a tree: what follows
# in the block comes after them.
close_repos() {
	repo_end
	render_repos
	REPO_KEYS=() REPO_NAMES=() REPO_BODIES=()
}

block_end() {
	$BLOCK_OPEN || return 0
	repo_end
	BLOCK_OPEN=false
	if $BLOCK_FLUSHED; then
		return 0
	fi
	render_repos
	block_header "$(block_outcome)"
	local text
	if block_collapsed; then
		for text in "${BLOCK_LINES[@]}"; do
			text="   $text"
			log_line "$text"
		done
	else
		for text in "${BLOCK_LINES[@]}"; do
			# The standard output leaves to the summary a warning or a problem of
			# a block it shows for other reasons: the log keeps the line.
			if is_summarized_line "$text"; then
				text="   $text"
				log_line "$text"
				continue
			fi
			put "   $text"
		done
	fi
	log_hidden_lines
}

# A plain line of a block (not a repo of the tree) that ends in a warning,
# a skip or an error, shown in the summary of the standard output.
is_summarized_line() {
	$VERBOSE && return 1
	$BLOCK_EXPANDED && return 1
	[[ "$1" == "  "* ]] || return 1
	[[ "$1" == *"$BADGE_MARK${BADGES[warn]}" || "$1" == *"$BADGE_MARK${BADGES[err]}" || "$1" == *"$BADGE_MARK${BADGES[skip]}" ]]
}

# A block that changed nothing is one line: the summary lists what to fix, so
# the block does not repeat it.
block_collapsed() {
	! $VERBOSE && ! $BLOCK_EXPANDED && ((BLOCK_CHANGES == 0))
}

# The lines of the block hidden without --verbose, only in the log.
log_hidden_lines() {
	local text
	for text in "${BLOCK_HIDDEN[@]}"; do
		log_line "     $text  [  OK  ]"
	done
	BLOCK_HIDDEN=()
}

# Prints what the block holds so far, before a question in the terminal: the rest
# of the block, and of the repo being processed, is then printed as it comes.
flush_block() {
	$BLOCK_OPEN && ! $BLOCK_FLUSHED || return 0
	local text
	close_repos
	block_header ""
	for text in "${BLOCK_LINES[@]}"; do
		put "   $text"
	done
	if [[ -n "$REPO_NAME" ]]; then
		put "   ${RULE}├─${RESET} ${TEXT}$REPO_NAME${RESET}"
		for text in "${REPO_LINES[@]}"; do
			put "        $text"
		done
	fi
	log_hidden_lines
	BLOCK_FLUSHED=true
}

# Asks in the terminal and leaves the answer, lowercase, in ASK_ANSWER (empty when
# not interactive). It runs in the current shell, never in $(...): the question and
# the block it belongs to must reach the terminal, and the live zone is stopped and
# erased first so it cannot cover them.
ASK_ANSWER=""
ask() {
	ASK_ANSWER=""
	$IS_INTERACTIVE || return 0
	flush_block
	local resume=false
	[[ -n "$LIVE_PID" ]] && resume=true && stop_activity
	read -r -p "        ${BOLD}$1${RESET} " ASK_ANSWER </dev/tty || ASK_ANSWER=""
	ASK_ANSWER="${ASK_ANSWER,,}"
	$resume && start_activity
	return 0
}

# A part of the output (computer, agents, workspace): its title and a rule.
heading() {
	block_end
	local rule
	printf -v rule '%*s' $((OUTPUT_WIDTH - ${#1} - 3)) ''
	put ""
	put " ${BOLD}${TITLE}$1${RESET} ${RULE}${rule// /━}${RESET}"
}

# ── next steps and summary ────────────────────────────────────────────────────

# Records a command for the user to run, shown in order at the end. Lower order
# comes first: 10 install, 20 shell, 30 configuration, 40 duplicates, 50 other.
next_step() {
	local order="$1" text="$2" step
	for step in "${NEXT_STEPS[@]}"; do
		[[ "${step#*$'\t'}" == "$text" ]] && return 0
	done
	NEXT_STEPS+=("$order"$'\t'"$text")
}

# The command that fixes the message just reported: shown under it in the summary.
fix_with() {
	local order="$1" text="$2" kind where message step
	if ((LAST_NOTE >= 0)); then
		IFS=$'\t' read -r kind where message step <<<"${NOTES[LAST_NOTE]}"
		if [[ -z "$step" ]]; then
			if $JSON_OUTPUT && [[ -v 'JSON_NOTE_RESULTS[$LAST_NOTE]' ]]; then
				local hint index="${JSON_NOTE_RESULTS[$LAST_NOTE]}"
				json_clean hint "$text"
				JSON_RESULTS[index]+=$'\x1f'"$hint"
			fi
			NOTES[LAST_NOTE]="$kind"$'\t'"$where"$'\t'"$message"$'\t'"$text"
			return 0
		fi
	fi
	next_step "$order" "$text"
}

# Prints "$1" (colored, of visible width $2) followed by "$3", the text wrapped
# under it. Every continuation line starts with $4.
put_wrapped() {
	local first="$1" width="$2" text="$3" indent="$4" room head
	log_line "$first$text"
	local LOG_FD=""
	room=$((OUTPUT_WIDTH - width))
	((room < 20)) && room=20
	split_visible "$text" "$room"
	head="$SPLIT_HEAD" text="$SPLIT_TAIL"
	put "$first$head"
	while [[ -n "$text" ]]; do
		split_visible "$text" "$room"
		put "$indent$SPLIT_HEAD"
		text="$SPLIT_TAIL"
	done
}

# The standard summary: one group per kind of message, with its title and count.
# Each place is on its own line, its messages under it with a short indent so
# they use the whole width, and under a message the command that fixes it.
print_notes_standard() {
	local wanted="$1" icon="$2" title="$3" color="$4" entry kind where message step count=0 previous=""
	for entry in "${NOTES[@]}"; do
		IFS=$'\t' read -r kind _ <<<"$entry"
		[[ "$kind" == "$wanted" ]] && count=$((count + 1))
	done
	((count)) || return 0
	put " $icon ${BOLD}$color$title${RESET} ${DIM}($count)${RESET}"
	for entry in "${NOTES[@]}"; do
		IFS=$'\t' read -r kind where message step <<<"$entry"
		[[ "$kind" == "$wanted" ]] || continue
		[[ "$where" == "$previous" ]] || put "   ${REPO}$where${RESET}"
		previous="$where"
		put_wrapped "     ${TEXT}" 5 "$message${RESET}" "     "
		[[ -n "$step" ]] && put_wrapped "       ${DIM}$ICON_FIX${RESET} " 9 "$step" "         "
	done
	put ""
}

# What this run changed, by block and repo: the details are in the blocks above.
print_changed() {
	((${#CHANGED_PLACES[@]})) || return 0
	local text="" place
	for place in "${CHANGED_PLACES[@]}"; do
		text+="${text:+${DIM} · ${RESET}}${TEXT}$place${RESET}"
	done
	put_wrapped " ${GREEN}$ICON_OK${RESET} ${BOLD}${GREEN}changed${RESET} ${DIM}(${#CHANGED_PLACES[@]})${RESET}  " 16 "$text" "                "
	put ""
}

# One list of the summary: the messages of a kind, aligned on where they come from.
print_notes() {
	local wanted="$1" title="$2" color="$3" entry kind where message step width=0 count=0 pad
	for entry in "${NOTES[@]}"; do
		IFS=$'\t' read -r kind where message step <<<"$entry"
		[[ "$kind" == "$wanted" ]] || continue
		count=$((count + 1))
		((${#where} > width)) && width=${#where}
	done
	((count)) || return 0
	put " ${BOLD}$color$title${RESET} ${DIM}($count)${RESET}"
	for entry in "${NOTES[@]}"; do
		IFS=$'\t' read -r kind where message step <<<"$entry"
		[[ "$kind" == "$wanted" ]] || continue
		printf -v pad '%*s' $((width - ${#where})) ''
		put "   ${REPO}$where${RESET}$pad  ${TEXT}$message${RESET}"
		[[ -n "$step" ]] && put "   $pad${where//?/ }  ${RULE}$ICON_ARROW${RESET} $step"
	done
	put ""
}

# The commands that belong to no message, in order.
print_next_steps() {
	((${#NEXT_STEPS[@]})) || return 0
	put " ${BOLD}${TITLE}other commands${RESET}"
	local number=0 text
	while IFS= read -r text; do
		number=$((number + 1))
		put "   ${DIM}$number.${RESET} $text"
	done < <(printf '%s\n' "${NEXT_STEPS[@]}" | sort -s -t $'\t' -k1,1n | cut -f2-)
	put ""
}

# Repos whose clone or fetch took long, and repos that failed: "<ws>/<repo>".
SLOW_REPOS=() FAILED_REPOS=()

print_slow_and_failed() {
	local text
	if ! $VERBOSE; then
		((${#FAILED_REPOS[@]})) && put " ${RED}$ICON_ERR${RESET} ${TITLE}failed repos${RESET}  ${TEXT}$(name_list "${FAILED_REPOS[@]}")${RESET}"
		if ((${#SLOW_REPOS[@]})); then
			printf -v text '%s · ' "${SLOW_REPOS[@]}"
			put " ${YELLOW}$ICON_WARN${RESET} ${TITLE}slow repos${RESET}  ${DIM}over ${SLOW_REPO_SECONDS}s${RESET}  ${text% · }"
		fi
		((${#FAILED_REPOS[@]} + ${#SLOW_REPOS[@]})) && put ""
		return 0
	fi
	if ((${#FAILED_REPOS[@]})); then
		put " ${TITLE}failed repos${RESET}  ${TEXT}$(name_list "${FAILED_REPOS[@]}")${RESET}$DOTS_MARK${BADGES[err]}"
	fi
	if ((${#SLOW_REPOS[@]})); then
		printf -v text '%s · ' "${SLOW_REPOS[@]}"
		put " ${TITLE}slow repos${RESET}  ${DIM}over ${SLOW_REPO_SECONDS}s${RESET}  ${text% · }$DOTS_MARK${BADGES[warn]}"
	fi
	((${#FAILED_REPOS[@]} + ${#SLOW_REPOS[@]})) && put ""
	return 0
}

has_summary_warnings() {
	local entry
	for entry in "${NOTES[@]}"; do
		[[ "$entry" == warning$'\t'* || "$entry" == local$'\t'* ]] && return 0
	done
	((${#SLOW_REPOS[@]} > 0))
}

print_summary_standard() {
	local elapsed="${DIM}${SECONDS}s${RESET}" separator
	brand_rule separator $((OUTPUT_WIDTH - 1))
	put ""
	put " $separator"
	put ""
	print_changed
	if $HAS_TTY; then
		print_notes_standard problem "${RED}$ICON_ERR${RESET}" "to fix" "$RED"
	else
		print_notes_standard problem "${RED}$ICON_ERR${RESET}" "to fix" "$RED" >&2
	fi
	print_notes_standard local "${YELLOW}$ICON_WARN${RESET}" "local changes and outdated repos" "$YELLOW"
	print_notes_standard warning "${BLUE}$ICON_INFO${RESET}" "warnings" "$BLUE"
	print_next_steps
	print_slow_and_failed
	print_memory_inventory
	if ((PROBLEM_COUNT)); then
		local noun="problems to solve" icon="${YELLOW}$ICON_WARN${RESET}"
		((PROBLEM_COUNT == 1)) && noun="problem to solve"
		((${#FAILED_REPOS[@]})) && icon="${RED}$ICON_ERR${RESET}"
		put " $icon ${BOLD}$PROBLEM_COUNT $noun${RESET}  ${DIM}·${RESET} $elapsed"
		[[ -n "$LOG_FILE" ]] && put "   ${DIM}log: $(tilde "$LOG_FILE")${RESET}"
	elif [[ "$MODE" == dry ]]; then
		put " ${CYAN}$ICON_DRY${RESET} ${BOLD}dry run finished${RESET}  ${DIM}·${RESET} $elapsed"
	elif has_summary_warnings; then
		put " ${YELLOW}$ICON_WARN ${BOLD}done with warnings${RESET}  ${DIM}·${RESET} $elapsed"
	else
		put " ${GREEN}$ICON_OK${RESET} ${BOLD}all in place${RESET}  ${DIM}·${RESET} $elapsed"
	fi
	return 0
}

print_summary() {
	block_end
	stop_activity
	if ! $VERBOSE; then
		print_summary_standard
		return 0
	fi
	# The rule of the live zone stays, once, between the blocks and the summary.
	local separator
	brand_rule separator $((OUTPUT_WIDTH - 1))
	put ""
	put " $separator"
	put ""
	print_changed
	if $HAS_TTY; then
		print_notes problem "to fix" "$RED"
	else
		print_notes problem "to fix" "$RED" >&2
	fi
	print_notes local "local changes and outdated repos" "$YELLOW"
	print_notes warning "warnings" "$BLUE"
	print_next_steps
	print_slow_and_failed
	print_memory_inventory
	local elapsed="${DIM}${SECONDS}s${RESET}"
	if ((PROBLEM_COUNT)); then
		local outcome="${BADGES[warn]}" noun="problems to solve"
		((${#FAILED_REPOS[@]})) && outcome="${BADGES[err]}"
		((PROBLEM_COUNT == 1)) && noun="problem to solve"
		put " ${BOLD}done: $PROBLEM_COUNT $noun${RESET}  ${DIM}·${RESET} $elapsed$DOTS_MARK$outcome"
	elif [[ "$MODE" == dry ]]; then
		put " ${BOLD}dry run finished${RESET}  ${DIM}·${RESET} $elapsed$DOTS_MARK${BADGES[dry]}"
	elif has_summary_warnings; then
		put " ${BOLD}done with warnings${RESET}  ${DIM}·${RESET} $elapsed$DOTS_MARK${BADGES[warn]}"
	else
		put " ${BOLD}all in place${RESET}  ${DIM}·${RESET} $elapsed$DOTS_MARK${BADGES[fine]}"
	fi
	put ""
	[[ -n "$LOG_FILE" ]] && put "   ${DIM}log: $(tilde "$LOG_FILE")${RESET}"
	return 0
}

# ── header ────────────────────────────────────────────────────────────────────

LOGO=(
	"┏━╸┏┓╻┏━╸┏━┓┏━┓┏┳┓┏┳┓┏━┓"
	"┣╸ ┃┗┫┃╺┓┣┳┛┣━┫┃┃┃┃┃┃┣━┫"
	"┗━╸╹ ╹┗━┛╹┗╸╹ ╹╹ ╹╹ ╹╹ ╹"
)

# The logo in the brand gradient, column by column.
print_logo() {
	local row width=${#LOGO[0]} stops=${#THEME_BRAND[@]} column text color
	put ""
	for row in "${LOGO[@]}"; do
		if ((stops == 0)); then
			put "   $row"
			continue
		fi
		text=""
		for ((column = 0; column < width; column++)); do
			theme_color color "${THEME_BRAND[column * stops / width]}"
			text+="$BOLD$color${row:column:1}"
		done
		put "   $text$RESET"
	done
	put "   ${DIM}personal context for agents, versioned and projected onto every machine${RESET}"
}

# The first line of a command that is not a full run, as eng status prints it:
# the brand word, the command in the title color and details in grey.
command_title() {
	echo "$(brand engramma)  ${TITLE}${1% }${RESET}${2:+  ${DIM}$2${RESET}}"
}

print_header() {
	local mode_label
	case "$MODE" in
		dry) mode_label="${CYAN}--dry-run${RESET} ${DIM}local preview${RESET}" ;;
		check)
			if $REFRESH; then
				mode_label="${DIM}check with remote refresh${RESET}"
			else
				mode_label="${DIM}local check${RESET}"
			fi
			;;
		*) mode_label="" ;;
	esac
	# Standard: the logo for setup and sync, a line of title otherwise.
	if ! $VERBOSE && [[ "$1" != setup* && "$1" != sync* ]]; then
		local where="no archive"
		[[ -n "$ENGRAMMA_DIR" ]] && where="$(tilde "$ENGRAMMA_DIR")"
		put ""
		put "$(brand engramma)  ${TITLE}$1${RESET}${mode_label:+  ${RULE}·${RESET} $mode_label}  ${RULE}·${RESET} ${DIM}$(hostname -s 2>/dev/null) · $where${RESET}"
		put "  ${DIM}$(header_details)${RESET}"
		start_activity
		return
	fi
	clear_for_header
	print_logo
	put ""
	put " $(brand ◆)  ${TITLE}$1${RESET}${mode_label:+  ${RULE}·${RESET} $mode_label}  ${RULE}·${RESET} ${DIM}$(hostname -s 2>/dev/null) · ${REF}$(engramma_revision)${RESET}"
	if [[ -n "$ENGRAMMA_DIR" ]]; then
		put "    ${DIM}archive: $(tilde "$ENGRAMMA_DIR")${RESET}"
	else
		put "    ${DIM}archive: ${RESET}${RED}not available${RESET}"
	fi
	put "    ${DIM}$(header_details)${RESET}"
	$VERBOSE || put "    ${DIM}one line per section, summary at the end; eng <workspace> or -v for details${RESET}"
	start_activity
}

# The version and, once the agent selection is loaded, the agents of this
# computer, Claude memory sync and the session-start hook.
header_details() {
	local text agent agents=""
	text="v$(cat "$PROGRAM_DIR/VERSION" 2>/dev/null || echo unknown)"
	if $AGENTS_LOADED; then
		for agent in "${KNOWN_AGENTS[@]}"; do
			agent_enabled "$agent" && agents+="${agents:+, }$agent"
		done
		text+=" · agents ${agents:-none}"
		if agent_enabled claude; then
			text+=" · Claude memory sync $CLAUDE_MEMORY"
			text+=" · session start $(config_value session_start)"
			if session_start_hook_installed; then
				text+=" (hook on)"
			else
				text+=" (hook off)"
			fi
		fi
	fi
	echo "$text"
}

engramma_revision() {
	[[ -n "$ENGRAMMA_DIR" ]] || { echo "no archive"; return; }
	git -C "$ENGRAMMA_DIR" log -1 --format='%h · %cs' 2>/dev/null || echo "no git"
}
