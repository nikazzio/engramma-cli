# shellcheck shell=bash
# shellcheck disable=SC2034 # the descriptions are shown by eng config (lib/commands.sh)

# The local configuration of this computer: "key = value" lines in
# ~/.config/engramma/config, # for comments. Every key has a default, a pattern
# for its valid values and a description; some also an environment variable,
# which wins over the file. A missing or invalid value means the default.

CONFIG_FILE="${XDG_CONFIG_HOME:-$HOME/.config}/engramma/config"
CONFIG_KEYS=(threads parallel icons theme courier workspaces_root logs_keep)
# shellcheck disable=SC2088 # the default is shown as written; config_path expands it
declare -A CONFIG_DEFAULTS=(
	[courier]=false [threads]=3 [parallel]=true [icons]=auto [theme]=auto
	[workspaces_root]="~/workspace" [logs_keep]=20
)
declare -A CONFIG_PATTERNS=(
	[courier]='^(true|false)$' [threads]='^[1-9][0-9]*$' [parallel]='^(true|false)$'
	[icons]='^(auto|nerd|unicode|ascii)$' [theme]='^(auto|mocha|basic)$'
	[workspaces_root]='^~?/[^[:space:]#]*$' [logs_keep]='^[1-9][0-9]*$'
)
declare -A CONFIG_EXPECTED=(
	[courier]="true or false" [threads]="a number from 1" [parallel]="true or false"
	[icons]="auto, nerd, unicode or ascii" [theme]="auto, mocha or basic"
	[workspaces_root]="an absolute path or one starting with ~/, without spaces"
	[logs_keep]="a number from 1"
)
declare -A CONFIG_DESCRIPTIONS=(
	[courier]="show the archive courier during interactive pushes"
	[threads]="repos cloned or updated at the same time"
	[parallel]="false updates one repo at a time"
	[icons]="symbols of the results; auto: unicode in a terminal, ascii elsewhere"
	[theme]="colors; auto: mocha on truecolor terminals, basic elsewhere"
	[workspaces_root]="where the directories of the workspaces are created"
	[logs_keep]="how many run logs are kept"
)
declare -A CONFIG_ENV=([icons]=ENGRAMMA_ICONS [theme]=ENGRAMMA_THEME)

# The last value of a key written in the file, empty when there is none.
config_file_value() {
	[[ -f "$CONFIG_FILE" ]] || return 0
	sed -nE "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*([^#[:space:]]*).*/\1/p" "$CONFIG_FILE" | tail -n 1
}

# Sets CONFIG_VALUE to the value in use for a key and CONFIG_SOURCE to where it
# comes from: the variable, file or default.
config_setting() {
	local key="$1" variable="${CONFIG_ENV[$1]:-}" value
	if [[ -n "$variable" && -n "${!variable:-}" && "${!variable}" =~ ${CONFIG_PATTERNS[$key]} ]]; then
		CONFIG_VALUE="${!variable}" CONFIG_SOURCE="$variable"
		return
	fi
	value="$(config_file_value "$key")"
	if [[ -n "$value" && "$value" =~ ${CONFIG_PATTERNS[$key]} ]]; then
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
		if [[ -n "$value" && ! "$value" =~ ${CONFIG_PATTERNS[$key]} ]]; then
			echo "$key = $value is not valid (expected ${CONFIG_EXPECTED[$key]}): using ${CONFIG_DEFAULTS[$key]}"
		fi
		variable="${CONFIG_ENV[$key]:-}"
		if [[ -n "$variable" && -n "${!variable:-}" && ! "${!variable}" =~ ${CONFIG_PATTERNS[$key]} ]]; then
			echo "$variable=${!variable} is not valid (expected ${CONFIG_EXPECTED[$key]})"
		fi
	done
}
