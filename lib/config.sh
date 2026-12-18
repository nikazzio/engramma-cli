# shellcheck shell=bash
# shellcheck disable=SC2034 # the descriptions are shown by eng config (lib/commands.sh)

# The local configuration of this computer: "key = value" lines in
# ~/.config/engramma/config, # for comments. Every key has a default, a pattern
# for its valid values, a description and an environment variable,
# ENGRAMMA_<KEY>, which wins over the file. A missing or invalid value means the
# default.

CONFIG_FILE="${XDG_CONFIG_HOME:-$HOME/.config}/engramma/config"
CONFIG_KEYS=(threads parallel icons theme color density width progress courier prune fetch_timeout default_agents session_start workspaces_root logs_keep context_budget_bytes)
# shellcheck disable=SC2088 # the default is shown as written; config_path expands it
declare -A CONFIG_DEFAULTS=(
	[courier]=false [threads]=3 [parallel]=true [icons]=auto [theme]=auto
	[color]=auto [density]=compact [width]=100 [progress]=live [prune]=ask
	[fetch_timeout]=20 [default_agents]=archive [session_start]=manual
	[workspaces_root]="~/workspace" [logs_keep]=20 [context_budget_bytes]=32768
)
declare -A CONFIG_PATTERNS=(
	[courier]='^(true|false)$' [threads]='^[1-9][0-9]*$' [parallel]='^(true|false)$'
	[icons]='^(auto|nerd|unicode|ascii)$' [theme]='^(auto|mocha|basic)$'
	[color]='^(auto|always|never)$' [density]='^(compact|detailed)$'
	[width]='^([4-9][0-9]|[1-9][0-9][0-9])$' [progress]='^(live|plain)$' [prune]='^(ask|never)$'
	[fetch_timeout]='^[1-9][0-9]*$'
	[default_agents]='^(archive|none|(claude|codex|copilot)(,(claude|codex|copilot))*)$'
	[session_start]='^(manual|off|check|update)$'
	[workspaces_root]='^~?/[^[:space:]#]*$' [logs_keep]='^[1-9][0-9]*$'
	[context_budget_bytes]='^[1-9][0-9]*$'
)
declare -A CONFIG_EXPECTED=(
	[courier]="true or false" [threads]="a number from 1" [parallel]="true or false"
	[icons]="auto, nerd, unicode or ascii" [theme]="auto, mocha or basic"
	[color]="auto, always or never" [density]="compact or detailed"
	[width]="a number from 40 to 999" [progress]="live or plain" [prune]="ask or never"
	[fetch_timeout]="seconds, from 1"
	[default_agents]="archive, none, or claude, codex, copilot separated by commas"
	[session_start]="manual, off, check or update"
	[workspaces_root]="an absolute path or one starting with ~/, without spaces"
	[logs_keep]="a number from 1"
	[context_budget_bytes]="bytes, from 1"
)
declare -A CONFIG_DESCRIPTIONS=(
	[courier]="show the archive courier during interactive pushes"
	[threads]="repos cloned or updated at the same time"
	[parallel]="false updates one repo at a time"
	[icons]="symbols of the results; auto: unicode in a terminal, ascii elsewhere"
	[theme]="colors; auto: mocha on truecolor terminals, basic elsewhere"
	[color]="colors; auto: only in a terminal; NO_COLOR, FORCE_COLOR and --color override it"
	[density]="detailed shows every check, as -v does"
	[width]="maximum width of the output lines"
	[progress]="live: progress zone at the bottom of the terminal; plain: lines as they come"
	[prune]="ask: sync asks to delete finished branches; never: it only lists them"
	[fetch_timeout]="seconds to wait for the archive remote"
	[default_agents]="agents of a computer without its own choice; archive: global/agents-defaults.txt"
	[session_start]="Claude Code hook at session start; check: fetch and report, update: also apply; manual: engramma leaves it alone"
	[workspaces_root]="where the directories of the workspaces are created"
	[logs_keep]="how many run logs are kept"
	[context_budget_bytes]="warning threshold in bytes for combined agent instruction files"
)
declare -A CONFIG_ENV=()
for config_key in "${CONFIG_KEYS[@]}"; do
	CONFIG_ENV[$config_key]="ENGRAMMA_${config_key^^}"
done
unset config_key

# The last value of a key written in the file, empty when there is none.
config_file_value() {
	[[ -f "$CONFIG_FILE" ]] || return 0
	sed -nE "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*([^#[:space:]]*).*/\1/p" "$CONFIG_FILE" | tail -n 1
}

# Whether a value is valid for a key: its pattern, and for default_agents no
# agent named twice.
config_valid() {
	[[ "$2" =~ ${CONFIG_PATTERNS[$1]} ]] || return 1
	[[ "$1" == default_agents ]] || return 0
	local agent seen=,
	for agent in ${2//,/ }; do
		[[ "$seen" != *",$agent,"* ]] || return 1
		seen+="$agent,"
	done
}

# Sets CONFIG_VALUE to the value in use for a key and CONFIG_SOURCE to where it
# comes from: the variable, file or default.
config_setting() {
	local key="$1" variable="${CONFIG_ENV[$1]:-}" value
	if [[ -n "$variable" && -n "${!variable:-}" ]] && config_valid "$key" "${!variable}"; then
		CONFIG_VALUE="${!variable}" CONFIG_SOURCE="$variable"
		return
	fi
	value="$(config_file_value "$key")"
	if [[ -n "$value" ]] && config_valid "$key" "$value"; then
		CONFIG_VALUE="$value" CONFIG_SOURCE=file
		return
	fi
	CONFIG_VALUE="${CONFIG_DEFAULTS[$key]}" CONFIG_SOURCE=default
}

# Prints the value in use for a key.
config_value() {
	local CONFIG_VALUE CONFIG_SOURCE
	config_setting "$1"
	printf '%s' "$CONFIG_VALUE"
}

# A path setting with ~/ expanded.
config_path() {
	local value
	value="$(config_value "$1")"
	printf '%s' "${value/#\~/$HOME}"
}

# One line per unknown key or invalid value, in the file or in the variables.
config_problems() {
	local key value variable
	if [[ -f "$CONFIG_FILE" ]]; then
		while IFS= read -r key; do
			[[ -n "${CONFIG_DEFAULTS[$key]+set}" ]] || echo "unknown key '$key' in $CONFIG_FILE"
		done < <(sed -nE 's/^[[:space:]]*([^#=[:space:]]+)[[:space:]]*=.*/\1/p' "$CONFIG_FILE" | sort -u)
	fi
	for key in "${CONFIG_KEYS[@]}"; do
		value="$(config_file_value "$key")"
		if [[ -n "$value" ]] && ! config_valid "$key" "$value"; then
			echo "$key = $value is not valid (expected ${CONFIG_EXPECTED[$key]}): using ${CONFIG_DEFAULTS[$key]}"
		fi
		variable="${CONFIG_ENV[$key]:-}"
		if [[ -n "$variable" && -n "${!variable:-}" ]] && ! config_valid "$key" "${!variable}"; then
			echo "$variable=${!variable} is not valid (expected ${CONFIG_EXPECTED[$key]})"
		fi
	done
}

is_config_key() {
	[[ -n "${1:-}" && -n "${CONFIG_DEFAULTS[$1]+set}" ]]
}

# The settings file with every key commented out at its default, for a new
# computer: each line shows the key, its default and what it does.
config_template() {
	local key line
	echo "# Engramma settings for this computer: one \"key = value\" per line, # starts a comment."
	echo "# eng config shows the values in use, eng config set <key> <value> changes one,"
	echo "# eng config unset <key> goes back to the default. ENGRAMMA_<KEY> overrides a key."
	for key in "${CONFIG_KEYS[@]}"; do
		line="# $key = ${CONFIG_DEFAULTS[$key]}"
		printf '%-34s # %s (%s)\n' "$line" "${CONFIG_DESCRIPTIONS[$key]}" "${CONFIG_EXPECTED[$key]}"
	done
}

# Writes the commented settings file when it does not exist yet.
ensure_config_file() {
	[[ ! -e "$CONFIG_FILE" ]] || return 0
	local staging
	mkdir -p -- "${CONFIG_FILE%/*}" || return 1
	staging="$(mktemp -- "$CONFIG_FILE.XXXXXXXX")" || return 1
	# A hard link fails when the file exists: a file written meanwhile by eng
	# config set is never replaced by the template.
	if config_template >"$staging" && { ln -- "$staging" "$CONFIG_FILE" 2>/dev/null || [[ -e "$CONFIG_FILE" ]]; }; then
		rm -f -- "$staging"
		return 0
	fi
	rm -f -- "$staging"
	return 1
}

# Writes "key = value" on the line of the key, keeping its comment: the first
# active line of the key, otherwise its commented line, otherwise at the end.
# Other active lines of the key are removed. With an empty value the line goes
# back to "# key = <default>", the key to its default.
config_file_set() {
	local key="$1" value="$2" content before
	[[ -e "$CONFIG_FILE" ]] || ensure_config_file || return 1
	before="$(installation_fingerprint "$CONFIG_FILE")" || return 1
	# The new content is complete before the file is replaced: a failure keeps it.
	# The value goes through the environment: awk -v would read its backslashes.
	content="$(CONFIG_SET_VALUE="$value" CONFIG_SET_DEFAULT="${CONFIG_DEFAULTS[$key]}" awk -v key="$key" '
		BEGIN { value = ENVIRON["CONFIG_SET_VALUE"]; fallback = ENVIRON["CONFIG_SET_DEFAULT"] }
		# The comment of a line: what follows "#" after the assignment, as the
		# reader sees it, with or without spaces before it.
		function comment_of(text) {
			sub("^[[:space:]]*#?[[:space:]]*" key "[[:space:]]*=[[:space:]]*[^#[:space:]]*", "", text)
			return (match(text, /#.*$/) ? substr(text, RSTART) : "")
		}
		function entry(text, comment) {
			sub(/^[[:space:]]+/, "", comment)
			return comment == "" ? text : sprintf("%-34s %s", text, comment)
		}
		{ lines[NR] = $0 }
		$0 ~ "^[[:space:]]*" key "[[:space:]]*=" {
			active[NR] = 1
			if (!first_active) first_active = NR
		}
		$0 ~ "^#[[:space:]]*" key "[[:space:]]*=" && !first_commented { first_commented = NR }
		END {
			target = first_active ? first_active : first_commented
			for (i = 1; i <= NR; i++) {
				if (i == target && value != "") {
					print entry(key " = " value, comment_of(lines[i]))
				} else if (i == target && i in active) {
					print entry("# " key " = " fallback, comment_of(lines[i]))
				} else if (!(i in active)) {
					print lines[i]
				}
			}
			if (value != "" && !target) print key " = " value
		}' "$CONFIG_FILE")" || return 1
	write_file_atomically "$CONFIG_FILE" "$before" printf '%s\n' "$content"
}

# eng config [path | get <key> | set <key> <value> | unset <key> | edit].
config_command() {
	local action="${1:-}" key="${2:-}" value="${3:-}" variable
	case "$action:$#" in
		:0) show_config; return ;;
		path:1) echo "$CONFIG_FILE"; return ;;
		edit:1) edit_config; return ;;
		get:2 | unset:2 | set:3) ;;
		*) fail_usage "Usage: eng config [path | get <key> | set <key> <value> | unset <key> | edit]" ;;
	esac
	is_config_key "$key" || fail_usage "Unknown setting: $key (settings: ${CONFIG_KEYS[*]})"
	variable="${CONFIG_ENV[$key]}"
	case "$action" in
		get) config_value "$key"; echo ;;
		set)
			config_valid "$key" "$value" ||
				fail_usage "Invalid value for $key: '$value' (expected ${CONFIG_EXPECTED[$key]})"
			if ! { lock_config && config_file_set "$key" "$value"; }; then
				say_fail "cannot write $(tilde "$CONFIG_FILE")"
				return 1
			fi
			say_done "$key = $value in $(tilde "$CONFIG_FILE")"
			[[ "$key" != session_start ]] || apply_session_start_setting || return 1
			;;
		unset)
			if ! { lock_config && config_file_set "$key" ""; }; then
				say_fail "cannot write $(tilde "$CONFIG_FILE")"
				return 1
			fi
			say_done "$key removed from $(tilde "$CONFIG_FILE"): default ${CONFIG_DEFAULTS[$key]}"
			[[ "$key" != session_start ]] || apply_session_start_setting || return 1
			;;
	esac
	if [[ "$action" != get && -n "${!variable:-}" ]]; then
		echo " ${DIM}$variable=${!variable} in this shell still overrides it${RESET}"
	fi
	return 0
}

# Opens the settings file in the editor of the terminal, then reports the lines
# that are not valid.
edit_config() {
	local editor="${VISUAL:-${EDITOR:-vi}}" problem problems=0
	ensure_config_file || { say_fail "cannot write $(tilde "$CONFIG_FILE")"; return 1; }
	# The editor may come with options, such as "code --wait".
	read -ra editor <<<"$editor"
	"${editor[@]}" "$CONFIG_FILE" || { say_fail "the editor ${editor[0]} exited with an error"; return 1; }
	while IFS= read -r problem; do
		echo " ${YELLOW}$ICON_WARN${RESET} $problem"
		problems=$((problems + 1))
	done < <(config_problems)
	((problems == 0)) || return 1
	say_done "settings checked: $(tilde "$CONFIG_FILE")"
}
