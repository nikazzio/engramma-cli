# shellcheck shell=bash
# shellcheck disable=SC2153 # FILE, REF, CMD and the other colors come from lib/theme.sh

GLOBAL_DIR="$ENGRAMMA_DIR/global"
GLOBAL_LINKS_FILE="$GLOBAL_DIR/links.txt"
GLOBAL_REQUIRES_FILE="$GLOBAL_DIR/requires.txt"

has_global_config() {
	[[ -f "$GLOBAL_LINKS_FILE" ]]
}

# Expands only the placeholders documented in the README, never arbitrary shell.
expand_global_destination() {
	local destination="$1" config_home="${XDG_CONFIG_HOME:-$HOME/.config}"
	local remaining="${destination//\$\{HOME\}/}"
	remaining="${remaining//\$\{CLAUDE_HOME\}/}"
	remaining="${remaining//\$\{CODEX_HOME\}/}"
	remaining="${remaining//\$\{COPILOT_HOME\}/}"
	remaining="${remaining//\$\{XDG_CONFIG_HOME\}/}"
	[[ "$remaining" != *'$'* ]] || return 1

	destination="${destination//\$\{CLAUDE_HOME\}/$CLAUDE_HOME}"
	destination="${destination//\$\{CODEX_HOME\}/$CODEX_HOME_DIR}"
	destination="${destination//\$\{COPILOT_HOME\}/$COPILOT_HOME_DIR}"
	destination="${destination//\$\{XDG_CONFIG_HOME\}/$config_home}"
	echo "${destination//\$\{HOME\}/$HOME}"
}

global_entries() {
	read_list_entries "$GLOBAL_LINKS_FILE"
}

link_global() {
	if ! has_global_config; then
		keep_removed_global_links
		return 0
	fi
	section "global files"
	keep_removed_global_links

	local source destination how rest tokens=()
	while read -r source destination how rest; do
		[[ -n "$destination" ]] || continue
		if ! destination="$(expand_global_destination "$destination")"; then
			problem "${FILE}$source${RESET}: placeholder not allowed in the destination ${DIM}(use the documented paths)${RESET}"
			continue
		fi
		read -ra tokens <<<"$how $rest"
		if ! global_link_enabled "$source" "$destination" "${tokens[@]}"; then
			release_disabled_integration_link "$source" "$destination" "${tokens[@]}"
			continue
		fi
		if [[ ! -f "$GLOBAL_DIR/$source" ]]; then
			problem "${FILE}$source${RESET}: listed in global/links.txt but missing from global/"
		elif [[ "$how" == merge ]]; then
			merge_global_file "$source" "$destination"
		else
			ensure_global_link "$source" "$destination"
		fi
	done < <(global_entries)
	if agent_enabled claude; then
		check_claude_hooks
		ensure_claude_archive_access
	fi
}

# The notes of the workspaces are links into the archive, and Claude Code allows
# a file through a link only when its real location is allowed too: the archive
# folder of this computer goes in permissions.additionalDirectories of the
# Claude Code settings, a value the merge keeps on this computer only.
ensure_claude_archive_access() {
	local settings="$CLAUDE_HOME/settings.json" archive destination how merged=false
	[[ -n "$PYTHON" && -f "$settings" && ! -L "$settings" ]] || return 0
	# Only a merged copy keeps a value of its own; a linked or unmanaged file is left as it is.
	while read -r _ destination how _; do
		# shellcheck disable=SC2016 # the placeholder is compared as written in links.txt
		[[ "$destination" == '${CLAUDE_HOME}/settings.json' && "$how" == merge ]] && merged=true
	done < <(global_entries)
	$merged && [[ ! -v 'MERGE_PENDING[$settings]' ]] || return 0
	archive="$(realpath -- "$ENGRAMMA_DIR")" || return 0
	if "$PYTHON" -c '
import json, sys
settings = json.load(open(sys.argv[1], encoding="utf-8"))
folders = settings.get("permissions", {}).get("additionalDirectories", []) if isinstance(settings, dict) else []
sys.exit(0 if isinstance(folders, list) and sys.argv[2] in folders else 1)
' "$settings" "$archive" 2>/dev/null; then
		fine "Claude Code can read the archive through the workspace links"
		return 0
	fi
	case "$MODE" in
		dry) would "archive folder $ICON_ARROW Claude Code permissions.additionalDirectories ${DIM}($(path "$archive"))${RESET}" ;;
		check)
			problem "Claude Code asks before reading the workspace notes: the archive folder is not in permissions.additionalDirectories"
			fix_with 30 "${CMD}eng setup${RESET} ${DIM}(adds $(path "$archive") on this computer only)${RESET}"
			;;
		*)
			local before
			before="$(installation_fingerprint "$settings")" || before=""
			if add_claude_archive_access "$settings" "$archive" "$before"; then
				# The settings stay a file engramma installed: uninstall still recognises them.
				track_installed_file "$settings" "$before"
				ok "archive folder added to Claude Code permissions.additionalDirectories ${DIM}(this computer only)${RESET}"
			else
				problem "cannot add the archive folder to $(path "$settings")"
			fi
			;;
	esac
}

add_claude_archive_access() (
	local settings="$1" archive="$2" staging
	staging="$(mktemp -- "$settings.engramma-XXXXXXXX")" || return 1
	trap 'rm -f -- "$staging"' EXIT
	"$PYTHON" -c '
import json, sys
path, archive, staging = sys.argv[1:]
settings = json.load(open(path, encoding="utf-8"))
permissions = settings.setdefault("permissions", {})
folders = permissions.get("additionalDirectories")
if not isinstance(folders, list):
    folders = []
permissions["additionalDirectories"] = folders + [archive]
with open(staging, "w", encoding="utf-8") as handle:
    json.dump(settings, handle, indent=2, ensure_ascii=False)
    handle.write("\n")
' "$settings" "$archive" "$staging" && publish_staged_file "$staging" "$settings" "$3"
)

# A file of an integration off on this computer is not linked. A link made before
# (the integration was on, or the archive marked the file only later) becomes an
# independent copy, as when the integration is turned off.
release_disabled_integration_link() {
	local source="$1" link="$2" integration
	integration="$(link_integration "${@:3}")"
	[[ -n "$integration" ]] && ! integration_enabled "$integration" || return 0
	[[ -L "$link" && "$(readlink -- "$link")" == "$GLOBAL_DIR/$source" ]] || return 0
	if [[ "$MODE" == check ]]; then
		problem "${FILE}$source${RESET}: integration $integration off on this computer, still linked in $(path "$link")"
		fix_with 30 "${CMD}eng setup${RESET} ${DIM}(turns the link into an independent copy)${RESET}"
	else
		detach_link "$link" "$source"
	fi
}

# A file removed from global/ leaves its link pointing nowhere on every computer
# where engramma had linked it. Like detach, the link becomes an independent copy,
# here of the last version in the history: the computer keeps working as before.
# The candidates are the destinations ever listed in links.txt, so an archive
# updated with a plain git pull and links made by older versions are covered too.
# Prints "<result>\t<source>\t<link>", result kept, failed, pending or uncommitted.
removed_global_links() {
	local mode="$1" source destination link commit
	is_engramma_repo || return 0
	while read -r source destination _; do
		[[ -n "$destination" ]] || continue
		link="$(expand_global_destination "$destination")" || continue
		[[ -L "$link" && "$(readlink -- "$link")" == "$GLOBAL_DIR/$source" && ! -e "$link" ]] || continue
		if engramma_git cat-file -e "HEAD:global/$source" 2>/dev/null; then
			printf 'uncommitted\t%s\t%s\n' "$source" "$link"
			continue
		fi
		if [[ "$mode" != run ]]; then
			printf 'pending\t%s\t%s\n' "$source" "$link"
			continue
		fi
		commit="$(engramma_git log -1 --format=%H --diff-filter=D -- "global/$source" 2>/dev/null)"
		if [[ -n "$commit" ]] && restore_removed_global_file "$commit^" "global/$source" "$link"; then
			printf 'kept\t%s\t%s\n' "$source" "$link"
		else
			printf 'failed\t%s\t%s\n' "$source" "$link"
		fi
	done < <(engramma_git log --format= -p -- "global/links.txt" 2>/dev/null |
		sed -nE 's/^[-+]([^-+].*)$/\1/p' | sed -E 's/[[:space:]]*#.*$//' | grep -vE '^[[:space:]]*$' | sort -u)
}

# Writes the file as it was in the given commit in place of the link.
restore_removed_global_file() (
	local revision="$1" file="$2" link="$3" entry permissions staging
	entry="$(engramma_git ls-tree "$revision" -- "$file")" || return 1
	case "${entry%% *}" in
		100644) permissions=644 ;;
		100755) permissions=755 ;;
		*) return 1 ;;
	esac
	staging="$(mktemp -- "${link}.engramma-XXXXXXXX")" || return 1
	trap 'rm -f -- "$staging"' EXIT
	engramma_git show "$revision:$file" >"$staging" &&
		chmod "$permissions" -- "$staging" &&
		mv -T -- "$staging" "$link"
)

keep_removed_global_links() {
	local result source link
	while IFS=$'\t' read -r result source link; do
		case "$result" in
			kept) ok "${FILE}$source${RESET}: removed from engramma, $(path "$link") is now an independent copy of its last version" ;;
			failed) problem "${FILE}$source${RESET}: removed from engramma, cannot restore its last version in $(path "$link")" ;;
			uncommitted) problem "${FILE}$source${RESET}: deleted in engramma but not committed, $(path "$link") points to nothing" ;;
			pending)
				if [[ "$MODE" == dry ]]; then
					would "${FILE}$source${RESET}: removed from engramma, $(path "$link") would become an independent copy of its last version"
				else
					problem "${FILE}$source${RESET}: removed from engramma, $(path "$link") points to nothing"
					fix_with 30 "${CMD}eng setup${RESET} ${DIM}(keeps its last version as an independent copy)${RESET}"
				fi
				;;
		esac
	done < <(removed_global_links "$MODE")
}

ensure_global_link() {
	local name="$1" link="$2"
	local target="$GLOBAL_DIR/$name"

	if [[ -L "$link" ]]; then
		if [[ "$(readlink "$link")" == "$target" ]]; then
			fine "${FILE}$name${RESET} $ICON_ARROW symlink ok"
		else
			problem "${FILE}$name${RESET}: symlink to $(path "$(readlink "$link")"), not to engramma: leaving it alone"
		fi
		return
	fi

	if [[ ! -e "$link" ]]; then
		link_global_file "$name" "$target" "$link" "symlink"
	elif cmp -s "$target" "$link"; then
		if [[ "$MODE" == run ]]; then
			if replace_global_link "$target" "$link"; then
				ok "${FILE}$name${RESET}: identical copy replaced by the link"
			else
				problem "${FILE}$name${RESET}: cannot replace the identical copy in $(path "$link")"
			fi
		else
			link_global_file "$name" "$target" "$link" "identical copy $ICON_ARROW symlink"
		fi
	else
		resolve_global_difference "$name" "$target" "$link"
	fi
}

link_global_file() {
	local name="$1" target="$2" link="$3" dry_message="$4"
	case "$MODE" in
		dry) would "${FILE}$name${RESET}: $dry_message ${DIM}($(path "$link"))${RESET}" ;;
		check) problem "${FILE}$name${RESET}: symlink missing ${DIM}($(path "$link"))${RESET}" ;;
		*)
			if ! mkdir -p -- "$(dirname "$link")" || ! ln -sT -- "$target" "$link"; then
				problem "${FILE}$name${RESET}: cannot create the link $(path "$link")"
				return 1
			fi
			track_installed_file "$link" absent
			ok "${FILE}$name${RESET} $ICON_ARROW symlink created ${DIM}($(path "$link"))${RESET}"
			;;
	esac
}

replace_global_link() (
	local target="$1" link="$2" staging
	staging="$(mktemp -d -- "${link}.engramma-XXXXXXXX")" || return 1
	trap 'rm -rf -- "$staging"' EXIT
	ln -sT -- "$target" "$staging/link" &&
		mv -T -- "$staging/link" "$link"
)

copy_global_file() (
	local source="$1" target="$2" staging
	[[ -w "$target" ]] || return 1
	staging="$(mktemp -- "${target}.engramma-XXXXXXXX")" || return 1
	trap 'rm -f -- "$staging"' EXIT
	cp -p -- "$source" "$staging" && mv -T -- "$staging" "$target"
)

# A program replaced the link with a file of its own (boost does it when it
# installs): in a terminal engramma asks which copy to keep, otherwise it says so.
resolve_global_difference() {
	local name="$1" target="$2" link="$3" answer="" conflict backup

	problem "${FILE}$name${RESET}: a program replaced the symlink with a different file ${DIM}($(path "$link"))${RESET}"
	conflict=$LAST_NOTE
	if [[ "$MODE" == run ]] && $IS_INTERACTIVE; then
		while true; do
			ask "keep [c] this computer's file (copied into engramma) · [e] engramma's file (local one backed up) · [d] diff · [s] skip?"
			answer="$ASK_ANSWER"
			[[ "$answer" == d ]] || break
			local line
			while IFS= read -r line; do
				screen_line "     $line"
			done < <(diff -u --label "engramma/$name" --label "$(tilde "$link")" "$target" "$link")
		done
	fi

	case "$answer" in
		c)
			backup="$BACKUP_DIR/global/$BACKUP_STAMP/archive/$name"
			if ! { mkdir -p -- "$(dirname "$backup")" && cp -a -- "$target" "$backup"; } 2>/dev/null; then
				problem "${FILE}$name${RESET}: archive backup failed, copies kept"
				return
			fi
			if ! copy_global_file "$link" "$target" 2>/dev/null; then
				problem "${FILE}$name${RESET}: copy into engramma failed, this computer's file left as it is ${DIM}($(path "$link"))${RESET}"
				return
			fi
			ok "${FILE}$name${RESET}: this computer's file copied into engramma"
			;;
		e)
			backup="$BACKUP_DIR/global/$BACKUP_STAMP/$name"
			if ! { mkdir -p "$(dirname "$backup")" && cp -a "$link" "$backup"; } 2>/dev/null; then
				problem "${FILE}$name${RESET}: backup failed, this computer's file left as it is ${DIM}($(path "$link"))${RESET}"
				return
			fi
			ok "${FILE}$name${RESET}: kept engramma's file, local backup in $(path "$backup")"
			;;
		*)
			next_step 30 "${CMD}eng setup${RESET} in an interactive terminal: diff of $name and choice of the copy to keep"
			return
			;;
	esac
	if ! replace_global_link "$target" "$link"; then
		problem "${FILE}$name${RESET}: link failed, local copy kept in $(path "$link")"
		return
	fi
	PROBLEM_COUNT=$((PROBLEM_COUNT - 1))
	BLOCK_ISSUES=$((BLOCK_ISSUES - 1))
	unset 'NOTES[conflict]'
	NOTES=("${NOTES[@]}")
	LAST_NOTE=$(("${#NOTES[@]}" - 1))
	ok "${FILE}$name${RESET} $ICON_ARROW symlink created ${DIM}($(path "$link"))${RESET}"
}

ENGRAMMA_STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/engramma"
# Merged files left with a conflict, a suspension or a failure in this run: nothing else touches them.
declare -A MERGE_PENDING=()

# A settings file that its program rewrites at every change (Claude Code does it
# with settings.json) cannot stay a link: engramma keeps the shared copy and
# merges it with the file of the computer, in both directions (lib/json_merge.py).
merge_global_file() {
	local name="$1" destination="$2"
	local target="$GLOBAL_DIR/$name" base="$ENGRAMMA_STATE_DIR/global/$name" before=""
	if [[ "$MODE" == run ]]; then before="$(installation_fingerprint "$destination")" || before=""; fi

	if [[ -z "$PYTHON" ]]; then
		problem "${FILE}$name${RESET}: cannot merge without python3 ${DIM}(sudo apt install python3)${RESET}"
		return
	fi

	if [[ -L "$destination" ]]; then
		if [[ "$(readlink "$destination")" != "$target" ]]; then
			problem "${FILE}$name${RESET}: symlink to $(path "$(readlink "$destination")"), not to engramma: leaving it alone"
			return
		fi
		case "$MODE" in
			dry) would "${FILE}$name${RESET}: symlink $ICON_ARROW copy with 3-way merge ${DIM}($(path "$destination"))${RESET}" ;;
			check) problem "${FILE}$name${RESET} is still a symlink: Claude Code rewrites it and breaks it ${DIM}(eng setup switches to the 3-way merge)${RESET}" ;;
			*)
				local conversion
				if conversion="$(run_json_merge "$target" "$destination" "$base" convert)" && [[ -z "$conversion" ]]; then
					track_installed_file "$destination" "$before"
					ok "${FILE}$name${RESET}: symlink $ICON_ARROW copy with 3-way merge ${DIM}($(path "$destination"))${RESET}"
				else
					problem "$name: settings conversion failed, link kept"
				fi
				;;
		esac
		return
	fi

	local merge_mode=dry choices=() conflicts=() result kind path detail
	if [[ "$MODE" == run ]]; then
		merge_mode=run
		if $IS_INTERACTIVE; then
			if ! result="$(run_json_merge "$target" "$destination" "$base" dry --show-values)"; then
				MERGE_PENDING[$destination]=1
				report_json_merge_failure "$name" "$result"
				return
			fi
			while IFS=$'\t' read -r kind path detail; do
				[[ "$kind" == conflict ]] && conflicts+=("$path"$'\t'"$detail")
			done <<<"$result"
		fi
	fi

	if ((${#conflicts[@]})) && [[ "$MODE" == run ]] && $IS_INTERACTIVE; then
		local conflict key answer
		for conflict in "${conflicts[@]}"; do
			key="${conflict%%$'\t'*}"
			warn "${FILE}$name${RESET} ${REF}$key${RESET}: changed on both sides"
			printf '     %s\n' "${conflict#*$'\t'}" >/dev/tty
			ask "keep [c] this computer · [e] engramma · [s] skip?"
			answer="$ASK_ANSWER"
			# By key, not by position: the file may change while the user answers.
			[[ "$answer" == c ]] && choices+=(--choose "$key=computer")
			[[ "$answer" == e ]] && choices+=(--choose "$key=engramma")
		done
	fi

	if ! result="$(run_json_merge "$target" "$destination" "$base" "$merge_mode" "${choices[@]}")"; then
		MERGE_PENDING[$destination]=1
		report_json_merge_failure "$name" "$result"
		return
	fi
	if grep -qE '^(blocked|invalid|conflict)'$'\t' <<<"$result"; then MERGE_PENDING[$destination]=1; fi
	if [[ "$MODE" == run ]]; then track_installed_file "$destination" "$before"; fi
	if [[ -z "$result" ]]; then
		fine "${FILE}$name${RESET}: 3-way merge, no differences"
		return
	fi
	while IFS=$'\t' read -r kind path detail; do
		case "$kind:$MODE" in
			blocked:*) problem "$name: merge suspended. $path" ;;
			invalid:*) problem "${FILE}$name${RESET}: invalid JSON, merge skipped ${DIM}($detail)${RESET}" ;;
			conflict:*)
				problem "${FILE}$name${RESET} ${REF}$path${RESET}: conflict, changed on both sides$($VERBOSE && echo " ${DIM}$detail${RESET}")"
				fix_with 30 "${CMD}eng setup${RESET} in an interactive terminal: resolve the conflicts in $name"
				;;
			applied:run) ok "${FILE}$name${RESET} ${REF}$path${RESET} ← engramma ${DIM}$detail${RESET}" ;;
			adopted:run) ok "${FILE}$name${RESET} ${REF}$path${RESET} $ICON_ARROW engramma ${DIM}$detail${RESET}" ;;
			applied:dry) would "${FILE}$name${RESET} ${REF}$path${RESET} ← engramma ${DIM}$detail${RESET}" ;;
			adopted:dry) would "${FILE}$name${RESET} ${REF}$path${RESET} $ICON_ARROW engramma ${DIM}$detail${RESET}" ;;
			applied:*) problem "${FILE}$name${RESET} ${REF}$path${RESET} ← engramma, to apply ${DIM}$detail${RESET}" ;;
			adopted:*) problem "${FILE}$name${RESET} ${REF}$path${RESET} $ICON_ARROW engramma, to adopt ${DIM}$detail${RESET}" ;;
		esac
	done <<<"$result"
}

# Claude Code settings leave out the hooks of the integrations off on this computer.
run_json_merge() {
	local text excluded=()
	if [[ "$2" == "$CLAUDE_HOME/settings.json" ]]; then
		while IFS= read -r text; do
			excluded+=(--exclude-hooks "$text")
		done < <(excluded_hook_texts)
	fi
	"$PYTHON" "$LIB_DIR/json_merge.py" "${@:1:4}" --state "$ENGRAMMA_STATE_DIR" "$ENGRAMMA_DIR" "${@:5}" "${excluded[@]}" 2>/dev/null
}

report_json_merge_failure() {
	local name="$1" result="$2" detail=""
	if [[ "$result" == failed$'\t\t'* ]]; then detail=" (${result#*$'\t\t'})"; fi
	problem "$name: settings merge failed$detail. Try again with eng setup"
}

# Makes the tools installed with mise visible even when the shell running the
# script has not activated mise (for example a command launched by Claude Code).
# ENGRAMMA_NO_MISE skips it where the tools are already on PATH (the tests).
use_mise_tools() {
	[[ -z "${ENGRAMMA_NO_MISE:-}" ]] || return 0
	local mise mise_path
	mise="$(mise_command)"
	[[ -n "$mise" ]] || return 0
	mise_path="$(cd "$HOME" && "$mise" env -s bash 2>/dev/null | sed -nE "s/^export PATH='(.*)'$/\1/p")"
	[[ -n "$mise_path" ]] && PATH="$mise_path"
	return 0
}

global_required_commands() {
	read_list_file "$GLOBAL_REQUIRES_FILE" | sed 's/#.*//' | awk '{ print $1 }'
}

is_global_requirement() {
	if $EXPLICIT_AGENTS; then
		case "$1" in claude | codex | copilot) agent_enabled "$1"; return ;; esac
	fi
	global_required_commands | grep -qxF "$1"
}

global_requirement_hint() {
	read_list_file "$GLOBAL_REQUIRES_FILE" | awk -v command="$1" '$1 == command' | head -n 1 |
		sed -nE 's/^[^#]*#[[:space:]]*//p'
}

check_global_commands() {
	[[ -f "$GLOBAL_REQUIRES_FILE" ]] || return 0

	# Missing commands grouped by how to install them, in the order of requires.txt.
	MISSING_HINTS=()
	MISSING_COMMANDS=()

	local line command optional hint
	while IFS= read -r line; do
		hint=""
		[[ "$line" == *'#'* ]] && hint="$(echo "${line#*#}" | sed -E 's/^[[:space:]]+//')"
		read -r command optional _ <<<"${line%%#*}"
		[[ -n "$command" ]] || continue
		if $EXPLICIT_AGENTS; then
			case "$command" in claude | codex | copilot) continue ;; esac
		fi
		keep_off_log "$hint"
		report_global_command "$command" "$optional" "$hint"
	done < <(read_list_file "$GLOBAL_REQUIRES_FILE")

	local index
	for index in "${!MISSING_HINTS[@]}"; do
		if [[ -n "${MISSING_HINTS[index]}" ]]; then
			next_step 10 "${CMD}${MISSING_HINTS[index]}${RESET} ${DIM}(install ${MISSING_COMMANDS[index]})${RESET}"
		else
			next_step 10 "install ${MISSING_COMMANDS[index]} ${DIM}(global/requires.txt does not say how)${RESET}"
		fi
	done

	check_zoxide_init
	check_code_graph_servers
}

# In an interactive setup, offers to run the install hint of requires.txt for a
# missing program, showing it first. Only a hint that starts with a program of
# this computer and reads as a shell command is offered: the others describe
# what to do by hand. The answer defaults to no.
offer_install() {
	local command="$1" hint="$2" program output
	[[ "$MODE" == run && -n "$hint" ]] && $IS_INTERACTIVE || return 1
	read -r program _ <<<"$hint"
	command -v "$program" >/dev/null && bash -n -c "$hint" 2>/dev/null || return 1
	ask "${REF}$command${RESET} is missing: run ${CMD}$hint${RESET} now? [y/N]"
	[[ "$ASK_ANSWER" == y || "$ASK_ANSWER" == yes ]] || return 1
	# The installer may ask for a password or a confirmation: the live zone stops
	# and its output goes directly to the terminal.
	local resume=false
	[[ -n "$LIVE_PID" ]] && resume=true && stop_activity
	printf '        %s$ %s%s\n' "$DIM" "$hint" "$RESET" >/dev/tty
	bash -c "$hint" </dev/tty >/dev/tty 2>&1
	$resume && start_activity
	hash -r
	if command -v "$command" >/dev/null; then
		ok "${REF}$command${RESET} installed with ${CMD}$hint${RESET}"
		return 0
	fi
	problem "${REF}$command${RESET} still not found after ${CMD}$hint${RESET} ${DIM}(see its output above; a new terminal may be needed)${RESET}"
	return 0
}

report_global_command() {
	local command="$1" optional="$2" hint="$3" how=""
	[[ -n "$hint" ]] && how=" ${DIM}($hint)${RESET}"

	if command -v "$command" >/dev/null; then
		fine "${REF}$command${RESET}"
		report_global_copies "$command" "$hint"
	elif [[ "$optional" == optional ]]; then
		fine "${REF}$command${RESET} missing, optional$how"
	elif ! offer_install "$command" "$hint"; then
		problem "${REF}$command${RESET} not installed$how"
		remember_missing_command "$command" "$hint"
	fi
}

remember_missing_command() {
	local command="$1" hint="$2" index
	for index in "${!MISSING_HINTS[@]}"; do
		if [[ "${MISSING_HINTS[index]}" == "$hint" ]]; then
			MISSING_COMMANDS[index]+=", $command"
			return
		fi
	done
	MISSING_HINTS+=("$hint")
	MISSING_COMMANDS+=("$command")
}

# Debian and Ubuntu install some programs under another name (the fd-find package
# gives fdfind): that file is a copy of the same program.
debian_command_name() {
	[[ "$1" == fd ]] && echo fdfind
	return 0
}

# Lists the distinct copies of a command on PATH. mise shims only redirect to the
# installed version, so they are not counted as copies.
command_copies() {
	local debian_name
	debian_name="$(debian_command_name "$1")"
	type -ap "$1" ${debian_name:+"$debian_name"} | grep -v '/shims/' | while read -r path; do
		realpath "$path"
	done | awk '!seen[$0]++'
}

# The copy to keep is the one installed the way requires.txt says: with mise when
# the hint names mise, otherwise the one that runs now.
copy_to_keep() {
	local copies="$1" hint="$2" keep=""
	[[ "$hint" == *mise* ]] && keep="$(grep -m 1 '/mise/installs/' <<<"$copies")"
	echo "${keep:-$(head -n 1 <<<"$copies")}"
}

report_global_copies() {
	local command="$1" hint="$2" copies keep path
	copies="$(command_copies "$command")"
	(($(wc -l <<<"$copies") > 1)) || return 0
	keep="$(copy_to_keep "$copies" "$hint")"

	if [[ "$keep" == "$(head -n 1 <<<"$copies")" ]]; then
		warn "${REF}$command${RESET}: $(wc -l <<<"$copies") installations found; the expected one is the first detected"
	else
		problem "${REF}$command${RESET}: $(wc -l <<<"$copies") installations found; the expected one is not the first detected"
	fi
	while read -r path; do
		if [[ "$path" == "$keep" ]]; then
			info "${DIM}$(path "$path")${RESET} ${GREEN}expected copy${RESET}"
		else
			info "${DIM}$(path "$path")${RESET} ${YELLOW}other copy${RESET}"
			next_step 40 "optional, remove the extra copy of $command: $(removal_command "$path")"
			suggest_credential_fix "$command" "$path"
		fi
	done <<<"$copies"
}

# How to remove a copy, from the place it was installed in.
removal_command() {
	local path="$1" package prefix
	case "$path" in
		"$HOME"/.nvm/*)
			echo "${CMD}rm -rf ~/.nvm${RESET} ${DIM}(all of nvm, with its node versions and the packages installed there; also remove its lines from the shell configuration, if any)${RESET}"
			;;
		*/lib/node_modules/*)
			prefix="${path%%/lib/node_modules/*}"
			package="${path#*/lib/node_modules/}"
			if [[ "$package" == @* ]]; then
				package="$(cut -d/ -f1-2 <<<"$package")"
			else
				package="${package%%/*}"
			fi
			echo "${CMD}$(tilde "$prefix")/bin/npm uninstall -g $package${RESET}"
			;;
		*/mise/installs/npm-*)
			package="${path#*/mise/installs/npm-}"
			package="npm:${package%%/*}"
			echo "${CMD}mise unuse -g $package && mise uninstall --all $package${RESET}"
			;;
		*/mise/installs/*)
			package="${path#*/mise/installs/}"
			package="${package%%/*}"
			echo "${CMD}mise unuse -g $package && mise uninstall --all $package${RESET}"
			;;
		/usr/* | /bin/* | /sbin/* | /opt/*)
			package="$(system_package_of "$path")"
			if [[ -n "$package" ]]; then
				echo "${CMD}sudo apt remove $package${RESET}"
			else
				echo "remove ${CMD}$path${RESET} with the tool that installed it"
			fi
			;;
		"$HOME"/*)
			echo "${CMD}rm $(tilde "$path")${RESET}"
			;;
		*)
			echo "remove ${CMD}$path${RESET} with the tool that installed it"
			;;
	esac
}

system_package_of() {
	command -v dpkg >/dev/null || return 0
	{ dpkg -S "$1" 2>/dev/null || dpkg -S "${1#/usr}" 2>/dev/null; } | head -n 1 | cut -d: -f1
}

# git can call a copy by its full path to log in (for example gh): after removing
# that copy, git must call the one that stays.
suggest_credential_fix() {
	local command="$1" path="$2" key value
	while read -r key value; do
		[[ -n "$key" && "$value" == *"$path"* ]] || continue
		next_step 41 "${CMD}git config --global --replace-all $key '${value//$path/$command}' '$path'${RESET} ${DIM}(the credential helper must point to the $command that stays)${RESET}"
	done < <(git config --global --get-regexp '^credential\..*helper$' 2>/dev/null)
}

# The rc file of the interactive shell, empty for a shell engramma does not know.
interactive_rc_file() {
	case "$(basename "${SHELL:-bash}")" in
		zsh) echo "$HOME/.zshrc" ;;
		bash) echo "$HOME/.bashrc" ;;
	esac
}

# True when an uncommented line of the rc file runs the program, by name or by a
# full or quoted path, followed by the subcommand. These all count:
#   eval "$(mise activate zsh)"
#   eval "$(~/.local/bin/mise activate zsh)"
#   eval "$("$HOME/.local/bin/mise" activate zsh)"
#   eval "$(mise activate)"
rc_runs() {
	local rc="$1" program="$2" subcommand="$3"
	grep -qsE "^[^#]*${program}[\"']?[[:space:]]+${subcommand}([[:space:])]|\$)" "$rc"
}

# The interactive shell gets the tools of mise only when its rc file activates it.
check_mise_activation() {
	local mise="$1" shell_name rc activation
	shell_name="$(basename "${SHELL:-bash}")"
	rc="$(interactive_rc_file)"
	[[ -n "$rc" ]] || return 0

	if rc_runs "$rc" mise activate; then
		fine "mise activate in $(path "$rc")"
	else
		problem "mise not activated in $(path "$rc"): the shell may not use the version the project asks for"
		# shellcheck disable=SC2016 # the rc must evaluate the command at shell startup
		printf -v activation 'eval "$(%q activate %s)"' "$mise" "$shell_name"
		fix_with 20 "${CMD}printf '%s\\n' '${activation//\'/\'\\\'\'}' >> $(tilde "$rc")${RESET}, then open a new terminal"
	fi
}

# The z command of zoxide exists only once its init line runs in the interactive shell.
check_zoxide_init() {
	is_global_requirement zoxide && command -v zoxide >/dev/null || return 0
	local shell_name rc
	shell_name="$(basename "${SHELL:-bash}")"
	rc="$(interactive_rc_file)"
	[[ -n "$rc" ]] || return 0

	if rc_runs "$rc" zoxide init; then
		fine "zoxide init in $(path "$rc")"
	else
		problem "zoxide not activated in $(path "$rc"): the z command to change directory is not available"
		fix_with 21 "${CMD}echo 'eval \"\$(zoxide init $shell_name)\"' >> $(tilde "$rc")${RESET}, then open a new terminal"
	fi
}

# code-review-graph answers Claude Code through an MCP server registered in the
# configuration of this computer (not linked: it holds machine data): setup
# registers it there, check says how.
check_code_graph_servers() {
	agent_enabled claude || return 0
	integration_enabled code-review-graph && command -v code-review-graph >/dev/null || return 0
	if grep -qs '"code-review-graph"' "$HOME/.claude.json"; then
		fine "MCP code-review-graph registered in Claude Code"
		return 0
	fi
	case "$MODE" in
		dry) would "MCP code-review-graph: would register it in Claude Code" ;;
		run) register_code_graph_server "Claude Code" claude mcp add -s user code-review-graph -- "$(code_graph_server)" serve --auto-watch ;;
		*)
			problem "MCP code-review-graph not registered in Claude Code ${DIM}(eng setup registers it)${RESET}"
			# shellcheck disable=SC2088 # shown to the user, who runs it in a shell
			fix_with 50 "${CMD}claude mcp add -s user code-review-graph -- ~/.local/share/mise/shims/code-review-graph serve --auto-watch${RESET}"
			;;
	esac
}

# The command the agents start for code-review-graph: the mise shim, which stays
# valid when mise updates the tool, or the program on PATH.
code_graph_server() {
	local shim="$HOME/.local/share/mise/shims/code-review-graph"
	if [[ -x "$shim" ]]; then echo "$shim"; else command -v code-review-graph; fi
}

# register_code_graph_server <agent label> <command...>: runs the agent's mcp add.
register_code_graph_server() {
	local label="$1" output
	shift
	if output="$(timeout 60 "$@" 2>&1 </dev/null)"; then
		show_tool_output "$output"
		ok "MCP code-review-graph registered in $label"
	else
		tool_failure "MCP code-review-graph: $1 mcp add failed" "$output"
	fi
}

# Claude Code installs the plugins of its settings at the start of a session;
# engramma installs them at once and shows the errors Claude Code reports.
check_claude_plugins() {
	is_global_requirement claude && command -v claude >/dev/null && [[ -n "$PYTHON" ]] || return 0
	[[ -f "$CLAUDE_HOME/settings.json" ]] || return 0

	local kind plugin detail
	while IFS=$'\t' read -r kind plugin detail; do
		case "$kind:$MODE" in
			missing:dry) would "claude plugin install $plugin" ;;
			missing:check) problem "${REF}$plugin${RESET}: enabled in settings.json, not installed ${DIM}(eng setup installs it)${RESET}" ;;
			missing:run) install_claude_plugin "$plugin" ;;
			error:*) keep_off_log "$detail"; problem "${REF}$plugin${RESET}: ${DIM}$detail${RESET}" ;;
			fine:*) fine "${REF}$plugin${RESET}" ;;
		esac
	done < <(timeout 60 claude plugin list --json 2>/dev/null </dev/null | "$PYTHON" -c '
import json, sys
settings = json.load(open(sys.argv[1], encoding="utf-8"))
try:
    installed = {item["id"]: item for item in json.load(sys.stdin)}
except ValueError:
    installed = {}
for plugin, enabled in settings.get("enabledPlugins", {}).items():
    if enabled is not True:
        continue
    item = installed.get(plugin)
    if item is None:
        print(f"missing\t{plugin}\t")
    elif item.get("errors"):
        first = item["errors"][0] if isinstance(item["errors"], list) else item["errors"]
        print("error", plugin, first.get("message", first) if isinstance(first, dict) else first, sep="\t")
    else:
        print(f"fine\t{plugin}\t")
' "$CLAUDE_HOME/settings.json")
}

install_claude_plugin() {
	local plugin="$1" output
	add_claude_marketplace "${plugin#*@}" || return 0
	if output="$(GIT_SSH_COMMAND="ssh -o BatchMode=yes -o ConnectTimeout=10" timeout 300 claude plugin install "$plugin" 2>&1 </dev/null)"; then
		show_tool_output "$output"
		ok "${REF}$plugin${RESET} installed ${DIM}(active after /reload-plugins or in the next session)${RESET}"
	else
		tool_failure "claude plugin install $plugin failed" "$output"
		ssh_agent_has_keys || next_step 15 "load the key into the SSH agent: open a terminal (keychain asks for the passphrase), then run again"
	fi
}

# The marketplaces declared in settings.json: registered in Claude Code, and with
# their automatic update (off by default for any marketplace not by Anthropic).
check_claude_marketplaces() {
	is_global_requirement claude && command -v claude >/dev/null && [[ -n "$PYTHON" ]] || return 0
	[[ -f "$CLAUDE_HOME/settings.json" ]] || return 0
	local registered name auto
	registered="$(timeout 60 claude plugin marketplace list --json 2>/dev/null </dev/null |
		"$PYTHON" -c 'import json, sys; print(" ".join(m.get("name", "") for m in json.load(sys.stdin)))' 2>/dev/null)"
	while IFS=$'\t' read -r name auto; do
		[[ -n "$name" ]] || continue
		if [[ " $registered " != *" $name "* ]]; then
			case "$MODE" in
				dry) would "marketplace ${REF}$name${RESET}: would register it in Claude Code" ;;
				check) problem "marketplace ${REF}$name${RESET} declared in settings.json but not registered in Claude Code ${DIM}(eng setup registers it)${RESET}" ;;
				*) add_claude_marketplace "$name" ;;
			esac
		elif [[ "$auto" == true ]]; then
			fine "marketplace ${REF}$name${RESET} · automatic update"
		else
			info "marketplace ${REF}$name${RESET}: automatic update off ${DIM}(updates only with /plugin marketplace update $name)${RESET}"
		fi
	done < <("$PYTHON" -c '
import json, sys
for name, entry in json.load(open(sys.argv[1], encoding="utf-8")).get("extraKnownMarketplaces", {}).items():
    print(name, "true" if entry.get("autoUpdate") is True else "false", sep="\t")
' "$CLAUDE_HOME/settings.json")
}

# Claude Code registers the marketplaces of its settings only when a session starts,
# so plugin install does not find a plugin of a marketplace added since. `marketplace
# add` also rewrites the settings entry (autoUpdate is lost): the declared one is put back.
add_claude_marketplace() {
	local name="$1" source entry output
	timeout 60 claude plugin marketplace list --json 2>/dev/null </dev/null |
		"$PYTHON" -c 'import json, sys; sys.exit(0 if any(m.get("name") == sys.argv[1] for m in json.load(sys.stdin)) else 1)' "$name" &&
		return 0
	source="$("$PYTHON" -c '
import json, sys
source = json.load(open(sys.argv[1], encoding="utf-8")).get("extraKnownMarketplaces", {}).get(sys.argv[2], {}).get("source", {})
print(source.get("url") or source.get("repo") or source.get("path") or "")
' "$CLAUDE_HOME/settings.json" "$name")"
	[[ -n "$source" ]] || return 0
	entry="$("$PYTHON" -c 'import json, sys; print(json.dumps(json.load(open(sys.argv[1], encoding="utf-8"))["extraKnownMarketplaces"][sys.argv[2]]))' "$CLAUDE_HOME/settings.json" "$name")"
	if output="$(GIT_SSH_COMMAND="ssh -o BatchMode=yes -o ConnectTimeout=10" timeout 300 claude plugin marketplace add "$source" 2>&1 </dev/null)"; then
		show_tool_output "$output"
		ok "marketplace ${REF}$name${RESET} registered in Claude Code"
		if ! restore_claude_marketplace_entry "$name" "$entry"; then
			problem "cannot restore the settings for marketplace $name"
			return 1
		fi
	else
		tool_failure "claude plugin marketplace add $name failed" "$output"
		ssh_agent_has_keys || next_step 15 "load the key into the SSH agent: open a terminal (keychain asks for the passphrase), then run again"
		return 1
	fi
}

restore_claude_marketplace_entry() (
	local settings before staging
	settings="$(realpath -e -- "$CLAUDE_HOME/settings.json")" || return 1
	before="$(installation_fingerprint "$settings")" || return 1
	staging="$(mktemp -- "$settings.engramma-XXXXXXXX")" || return 1
	trap 'rm -f -- "$staging"' EXIT
	"$PYTHON" -c '
import json, sys
settings_path, name, declared = sys.argv[1], sys.argv[2], json.loads(sys.argv[3])
settings = json.load(open(settings_path, encoding="utf-8"))
if settings.get("extraKnownMarketplaces", {}).get(name) == declared:
    sys.exit(0)
settings.setdefault("extraKnownMarketplaces", {})[name] = declared
print(json.dumps(settings, ensure_ascii=False, indent=2))
' "$settings" "$1" "$2" >"$staging" || return 1
	[[ -s "$staging" ]] || return 0
	[[ "$(realpath -e -- "$CLAUDE_HOME/settings.json")" == "$settings" ]] &&
		publish_staged_file "$staging" "$settings" "$before"
)

# Claude Code runs the hooks of its settings at every event: a script that does not
# exist makes each of them fail.
check_claude_hooks() {
	local path owner hint integration_hint
	while read -r path; do
		[[ -n "$path" && ! -e "$path" ]] || continue
		owner="$(hook_owner "$path")"
		hint="" integration_hint=""
		if [[ -n "$owner" ]]; then
			hint="$(global_requirement_hint "$owner")"
			integration_hint="$(integration_install_hint "$owner")"
			keep_off_log "$hint" "$integration_hint"
		fi
		if [[ -z "$owner" ]]; then
			problem "Claude Code hook to $(path "$path"): file does not exist, every event will fail"
			fix_with 35 "$(path "$path") missing: install what provides it, or remove the hook with ${CMD}/hooks${RESET} in Claude Code"
		elif command -v "$owner" >/dev/null; then
			problem "Claude Code hook to $(path "$path"): file does not exist, $owner installs it"
			fix_with 35 "reinstall the hooks of $owner: ${CMD}${hint:-$integration_hint}${RESET}"
		else
			# A program of requires.txt has its own line with the install command.
			problem "Claude Code hook to $(path "$path"): file does not exist, it comes with $owner"
			[[ -n "$hint" || -z "$integration_hint" ]] || fix_with 35 "install $owner: ${CMD}$integration_hint${RESET}"
		fi
	done < <(claude_settings_files | while read -r settings; do claude_hook_paths "$settings"; done | sort -u)
}

# The settings Claude Code reads now, and the ones engramma links in their place.
claude_settings_files() {
	[[ -f "$CLAUDE_HOME/settings.json" ]] && echo "$CLAUDE_HOME/settings.json"
	# shellcheck disable=SC2016 # the placeholder is compared as written in links.txt
	global_source_for '${CLAUDE_HOME}/settings.json'
}

# Paths under the home folder named by the commands of the settings, written as
# the home path, ~ or $HOME.
claude_hook_paths() {
	local text excluded=()
	while IFS= read -r text; do
		excluded+=(-e "$text")
	done < <(excluded_hook_texts)
	claude_settings_commands "$1" | { if ((${#excluded[@]})); then grep -vF "${excluded[@]}"; else cat; fi; } |
		grep -oE "(\\\$HOME|~|$HOME)/[^\"' :\\\\]+" |
		sed -E "s#^(\\\$HOME|~)#$HOME#"
}

# Every "command" value of a settings file, one per line, wherever it is in the JSON.
claude_settings_commands() {
	[[ -n "$PYTHON" ]] || return 0
	"$PYTHON" -c '
import json, sys
def walk(value):
    if isinstance(value, dict):
        for key, item in value.items():
            if key == "command" and isinstance(item, str):
                print(" ".join(item.splitlines()))
            else:
                walk(item)
    elif isinstance(value, list):
        for item in value:
            walk(item)
try:
    walk(json.load(open(sys.argv[1], encoding="utf-8")))
except (OSError, ValueError):
    pass
' "$1"
}

# The program of requires.txt or the integration that a path belongs to: a file named after it
# (boost-hook-claude.sh) or a folder with its name (mise/shims).
hook_owner() {
	local name folder command integration
	while read -r integration; do
		if [[ "$1" == *"$(integration_hook_text "$integration")"* ]]; then
			echo "$integration"
			return
		fi
	done < <(archive_integrations)
	name="$(basename "$1")"
	folder="/$(dirname "${1#"$HOME"/}")/"
	while read -r command; do
		if [[ "$name" == "$command"[-_.]* || "$folder" == */"$command"/* ]]; then
			echo "$command"
			return
		fi
	done < <(global_required_commands; archive_integrations)
}

detach_global() {
	has_global_config || return 0
	section "global files"

	local source destination
	while read -r source destination _; do
		destination="$(expand_global_destination "$destination")" || continue
		detach_link "$destination" "$source"
	done < <(global_entries)
}
