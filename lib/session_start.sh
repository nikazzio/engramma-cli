# shellcheck shell=bash

# The Claude Code hook that runs "engramma session-start" when a session starts
# or resumes. It belongs to this computer: the session_start setting chooses it,
# the settings merge never carries it between computers (lib/json_merge.py) and
# lib/session_hook.py adds, replaces or removes only that hook.
#
#   manual  engramma neither adds nor removes the hook; if present it works as update
#   off     engramma removes the hook
#   check   the hook fetches the archive and reports, without changing any file
#   update  the hook also fast-forwards the archive and merges the shared settings

SESSION_START_COMMAND='[ ! -x ~/.local/bin/engramma ] || ~/.local/bin/engramma session-start'
# shellcheck disable=SC2034 # read by the option parsing in bin/sync.sh
SESSION_START_MODES="manual off check update"
REQUESTED_SESSION_START=""

# session_hook <status|install|remove> <settings file> [command]
session_hook() {
	ENGRAMMA_MERGE_STATE="$ENGRAMMA_STATE_DIR" "$PYTHON" -I "$LIB_DIR/session_hook.py" "$@"
}

# absent, installed, different, missing or invalid: see lib/session_hook.py.
session_hook_state() {
	[[ -n "$PYTHON" ]] || { echo invalid; return; }
	session_hook status "$CLAUDE_HOME/settings.json" "$SESSION_START_COMMAND"
}

session_start_hook_installed() {
	[[ "$(session_hook_state)" =~ ^(installed|different)$ ]]
}

# Adds or removes the hook; prints changed or unchanged, the reason on failure.
change_session_hook() {
	local action="$1"
	if [[ "$action" == install ]]; then
		session_hook install "$CLAUDE_HOME/settings.json" "$SESSION_START_COMMAND" 2>&1
	else
		session_hook remove "$CLAUDE_HOME/settings.json" 2>&1
	fi
}

# eng setup --session-start <mode>: saved in the settings of this computer.
apply_session_start_request() {
	[[ -n "$REQUESTED_SESSION_START" ]] || return 0
	[[ "$(config_file_value session_start)" != "$REQUESTED_SESSION_START" ]] || return 0
	if [[ "$MODE" != run ]]; then
		would "would set session_start = $REQUESTED_SESSION_START in $(path "$CONFIG_FILE")"
		# The preview below shows the hook as it would be with the new value.
		export ENGRAMMA_SESSION_START="$REQUESTED_SESSION_START"
	elif lock_config && config_file_set session_start "$REQUESTED_SESSION_START"; then
		ok "session_start = $REQUESTED_SESSION_START in $(path "$CONFIG_FILE")"
	else
		problem "cannot write $(path "$CONFIG_FILE"): session_start not changed"
		return 1
	fi
}

# The hook compared with the session_start setting: setup adds or removes it,
# check and the previews say what they would do.
report_session_start_hook() {
	local setting state settings="$CLAUDE_HOME/settings.json"
	section "session start"
	apply_session_start_request || return 0
	if [[ -z "$PYTHON" ]]; then
		problem "session-start hook: python3 not found, hook not checked"
		return 0
	fi
	setting="$(config_value session_start)"
	state="$(session_hook_state)"
	if [[ -L "$settings" ]]; then
		# Linked to the archive: the hook in it, if any, is the same on every computer that links it.
		if [[ "$setting" == manual ]]; then
			info "session_start = manual: $(path "$settings") is linked to the archive, so its hooks are shared by the computers that link it"
		else
			problem "session_start = $setting needs $(path "$settings") as a file of this computer, not a link ${DIM}(merge in global/links.txt)${RESET}"
		fi
		return 0
	fi
	case "$state" in
		invalid)
			problem "$(path "$settings") is not valid JSON or its hooks are not in the documented shape: session-start hook not checked"
			return 0
			;;
	esac
	case "$setting:$state" in
		manual:installed | manual:different)
			info "session_start = manual: hook added outside engramma, works as update ${DIM}(eng config set session_start check, update or off to manage it)${RESET}"
			;;
		manual:*)
			info "session_start = manual: no hook ${DIM}(eng config set session_start check or update to add it)${RESET}"
			;;
		off:installed | off:different) session_hook_change remove "$setting" ;;
		off:*) fine "session_start = off: no hook" ;;
		*:installed) fine "session_start = $setting: hook in $(path "$settings")" ;;
		*:different) session_hook_change install "$setting" replace ;;
		*) session_hook_change install "$setting" ;;
	esac
	if [[ "$setting" != off ]] && session_start_hook_installed && [[ ! -x "$ENGRAMMA_COMMAND_LINK" ]]; then
		problem "the session-start hook runs $(tilde "$ENGRAMMA_COMMAND_LINK"), which is missing: the hook does nothing ${DIM}(eng setup links the command)${RESET}"
	fi
	report_shared_session_hook
}

# session_hook_change <install|remove> <setting> [replace]
session_hook_change() {
	local action="$1" setting="$2" settings="$CLAUDE_HOME/settings.json" result what message
	case "$action:${3:-}" in
		install:replace) what="replace the session-start hook with the standard one" message="replaced the session-start hook" ;;
		install:*) what="add the session-start hook" message="added the session-start hook" ;;
		*) what="remove the session-start hook" message="removed the session-start hook" ;;
	esac
	case "$MODE" in
		dry) would "would $what in $(path "$settings") ${DIM}(session_start = $setting)${RESET}" ;;
		check) problem "session_start = $setting, but the hook does not match: eng setup will $what" ;;
		*)
			if ! result="$(change_session_hook "$action")"; then
				problem "session-start hook: $result"
			elif [[ "$result" == changed ]]; then
				ok "$message in $(path "$settings") ${DIM}(session_start = $setting)${RESET}"
			fi
			;;
	esac
}

# The archive copies of Claude's settings that still carry the hook: the merge
# leaves it out, so it no longer reaches any computer.
report_shared_session_hook() {
	has_global_config || return 0
	local source destination how rest state
	while read -r source destination how rest; do
		[[ "$how" == merge && -f "$GLOBAL_DIR/$source" ]] || continue
		destination="$(expand_global_destination "$destination")" || continue
		[[ "$destination" == "$CLAUDE_HOME/settings.json" ]] || continue
		state="$(session_hook status "$GLOBAL_DIR/$source")"
		[[ "$state" =~ ^(installed|different)$ ]] || continue
		info "global/$source in the archive still has a session-start hook: the merge ignores it, each computer chooses with session_start ${DIM}(delete it from that file, then eng save global)${RESET}"
	done < <(global_entries)
}

# eng config set or unset session_start: the hook follows the new value at once.
apply_session_start_setting() {
	local setting result action
	setting="$(config_value session_start)"
	if [[ "$setting" == manual ]]; then
		if session_start_hook_installed; then
			echo " ${DIM}engramma no longer manages the session-start hook: it stays in $(tilde "$CLAUDE_HOME/settings.json")${RESET}"
		fi
		return 0
	fi
	if [[ ! -d "$CLAUDE_HOME" ]]; then
		echo " ${DIM}Claude Code settings not found in $(tilde "$CLAUDE_HOME"): eng setup adds the hook once Claude Code is set up${RESET}"
		return 0
	fi
	[[ -n "$PYTHON" ]] || { say_fail "python3 not found: session-start hook not changed"; return 1; }
	action=install
	[[ "$setting" != off ]] || action=remove
	if ! result="$(change_session_hook "$action")"; then
		say_fail "session-start hook not changed: $result"
		return 1
	fi
	[[ "$result" == changed ]] || return 0
	if [[ "$action" == install ]]; then
		say_done "session-start hook added to $(tilde "$CLAUDE_HOME/settings.json")"
	else
		say_done "session-start hook removed from $(tilde "$CLAUDE_HOME/settings.json")"
	fi
}

# eng detach all and its --uninstall: the hook would call a command that is gone.
# A settings file still linked to the archive is left alone: its hooks are shared.
detach_session_start_hook() {
	[[ -n "$PYTHON" && ! -L "$CLAUDE_HOME/settings.json" ]] && session_start_hook_installed || return 0
	local settings="$CLAUDE_HOME/settings.json" result
	if [[ "$MODE" == dry ]]; then
		would "would remove the session-start hook from $(path "$settings")"
	elif result="$(change_session_hook remove)"; then
		ok "removed the session-start hook from $(path "$settings")"
	else
		problem "session-start hook: $result"
	fi
}
