# shellcheck shell=bash
# shellcheck disable=SC2153 # FILE, REF, CMD and the other colors come from lib/theme.sh

# Tools that change how the agents work, active only when global/integrations.txt
# names them, one per line: <name> [hooks=<text>] [# how to install it]. engramma
# knows how the known ones show up in the program, in Claude Code and in Codex;
# any other name is a custom integration, with no checks of its own. hooks=<text>
# marks the Claude Code hooks whose command contains the text as belonging to the
# integration (without it, the name of the integration), and links.txt marks its
# files with @<name>.
#
# Each computer can keep only some of them active (eng setup --integrations):
# where one is off, its hooks and files stay in the archive and are left out here.

INTEGRATIONS_FILE="$GLOBAL_DIR/integrations.txt"
KNOWN_INTEGRATIONS=(boost caveman code-review-graph repomix)
INTEGRATION_SELECTION=all
REQUESTED_INTEGRATIONS=""

# The "# how to install it" of an integration of the archive.
integration_install_hint() {
	read_list_file "$INTEGRATIONS_FILE" 2>/dev/null | awk -v name="$1" '$1 == name' | head -n 1 |
		sed -nE 's/^[^#]*#[[:space:]]*//p'
}

# The integrations listed in the archive, in their order.
archive_integrations() {
	read_list_entries "$INTEGRATIONS_FILE" 2>/dev/null | awk '{ print $1 }'
}

# The value of key=value on the line of an integration, empty when absent.
integration_property() {
	read_list_entries "$INTEGRATIONS_FILE" 2>/dev/null |
		awk -v name="$1" -v key="$2=" '$1 == name { for (i = 2; i <= NF; i++) if (index($i, key) == 1) print substr($i, length(key) + 1) }'
}

valid_integration_selection() {
	[[ "$1" =~ ^(all|none|[a-z0-9][a-z0-9-]*(,[a-z0-9][a-z0-9-]*)*)$ ]]
}

integration_selected() {
	case "$INTEGRATION_SELECTION" in
		all) return 0 ;;
		none) return 1 ;;
		*) [[ ",$INTEGRATION_SELECTION," == *",$1,"* ]] ;;
	esac
}

integration_enabled() {
	archive_integrations | grep -qxF "$1" && integration_selected "$1"
}

# The text that marks the Claude Code hooks of an integration: its hooks= value,
# otherwise its name (boost-hook-claude.sh belongs to boost).
integration_hook_text() {
	local text
	text="$(integration_property "$1" hooks)"
	echo "${text:-$1}"
}

# The hook texts of the integrations of the archive that are off on this computer.
excluded_hook_texts() {
	local name
	while read -r name; do
		integration_selected "$name" || integration_hook_text "$name"
	done < <(archive_integrations)
}

# The integration a links.txt entry belongs to: its @name after the destination.
link_integration() {
	local token
	for token in "$@"; do
		[[ "$token" == @?* ]] && echo "${token#@}" && return
	done
	return 0
}

integration_profile_path() {
	local key
	key="$(printf '%s' "$1" | sha256sum)" || return 1
	printf '%s/%s\n' "${XDG_CONFIG_HOME:-$HOME/.config}/engramma/integration-profiles" "${key%% *}"
}

# The selection saved on this computer for this archive; without one every
# integration of the archive is active.
load_integration_profile() {
	local profile entries=()
	profile="$(integration_profile_path "$ENGRAMMA_DIR")" || return 1
	[[ -e "$profile" ]] || return 0
	if ! mapfile -t entries <"$profile" || ((${#entries[@]} != 1)) || ! valid_integration_selection "${entries[0]}"; then
		say_fail "invalid integration selection in $profile"
		return 1
	fi
	INTEGRATION_SELECTION="${entries[0]}"
}

save_integration_profile() (
	local profile staging
	profile="$(integration_profile_path "$ENGRAMMA_DIR")" || return 1
	lock_config || return 1
	mkdir -p -- "${profile%/*}" || return 1
	staging="$(mktemp -- "$profile.XXXXXXXX")" || return 1
	trap 'rm -f -- "$staging"' EXIT
	printf '%s\n' "$1" >"$staging" && mv -T -- "$staging" "$profile"
)

# eng setup --integrations: every name must be in the archive. Files of the
# integrations turned off are detached; their hooks leave with the next merge.
apply_integration_request() {
	local name names=() tokens=() before="$PROBLEM_COUNT" previous="$INTEGRATION_SELECTION" source destination rest
	block "integration selection" "this computer"
	if [[ "$REQUESTED_INTEGRATIONS" != all && "$REQUESTED_INTEGRATIONS" != none ]]; then
		IFS=, read -ra names <<<"$REQUESTED_INTEGRATIONS"
		for name in "${names[@]}"; do
			archive_integrations | grep -qxF "$name" || problem "$name: not in $(tilde "$INTEGRATIONS_FILE")"
		done
	fi
	((PROBLEM_COUNT == before)) || return 1
	INTEGRATION_SELECTION="$REQUESTED_INTEGRATIONS"
	while read -r source destination rest; do
		read -ra tokens <<<"$rest"
		name="$(link_integration "${tokens[@]}")"
		if [[ -z "$name" ]] || integration_selected "$name"; then continue; fi
		(INTEGRATION_SELECTION="$previous" && integration_selected "$name") || continue
		destination="$(expand_global_destination "$destination")" || continue
		detach_link "$destination" "$source"
	done < <(global_entries)
	((PROBLEM_COUNT == before)) || return 1
	if [[ "$MODE" == dry ]]; then
		would "would save the selection for this computer: $REQUESTED_INTEGRATIONS"
	elif ! save_integration_profile "$REQUESTED_INTEGRATIONS"; then
		problem "cannot save the integration selection"
		return 1
	else
		ok "selection saved for this computer: $REQUESTED_INTEGRATIONS"
	fi
}

# The state of one part of an integration: ok, missing, or none when the part
# does not exist for that integration (or the agent is not installed).
integration_part() {
	local name="$1" part="$2"
	case "$part" in
		program)
			case "$name" in
				boost | code-review-graph) command -v "$name" >/dev/null && echo ok || echo missing ;;
				*) echo none ;;
			esac
			;;
		claude)
			command -v claude >/dev/null || { echo none; return; }
			agent_requirement_enabled claude || { echo none; return; }
			local settings="$CLAUDE_HOME/settings.json"
			case "$name" in
				boost) grep -qs 'boost-hook-claude' "$settings" && echo ok || echo missing ;;
				code-review-graph) grep -qs '"code-review-graph"' "$HOME/.claude.json" && echo ok || echo missing ;;
				caveman | repomix)
					local pattern='caveman@*'
					[[ "$name" == repomix ]] && pattern='*@repomix'
					"$PYTHON" -c '
import json, sys
from fnmatch import fnmatchcase
try:
    with open(sys.argv[1], encoding="utf-8") as stream:
        plugins = json.load(stream).get("enabledPlugins", {})
    enabled = any(fnmatchcase(name, sys.argv[2]) and value is True for name, value in plugins.items())
except (OSError, ValueError, AttributeError):
    enabled = False
sys.exit(0 if enabled else 1)
' "$settings" "$pattern" && echo ok || echo missing
					;;
			esac
			;;
		codex)
			command -v codex >/dev/null || { echo none; return; }
			agent_requirement_enabled codex || { echo none; return; }
			case "$name" in
				boost) [[ -f "$CODEX_HOME_DIR/BOOST.md" ]] && echo ok || echo missing ;;
				caveman) [[ -d "$CODEX_HOME_DIR/caveman" ]] && echo ok || echo missing ;;
				code-review-graph) grep -qs '^\[mcp_servers\.code-review-graph\]' "$CODEX_CONFIG" && echo ok || echo missing ;;
				repomix) [[ -d "$CODEX_SKILLS_DIR/repomix-explorer" || -d "$CODEX_HOME_DIR/skills/repomix-explorer" ]] && echo ok || echo missing ;;
			esac
			;;
	esac
}

integration_mark() {
	case "$1" in
		ok) printf '%s' "${GREEN}●${RESET}" ;;
		missing) printf '%s' "${RED}○${RESET}" ;;
		*) printf '%s' "${DIM}–${RESET}" ;;
	esac
}

# eng integrations: the active integrations, with the state of the program and of
# each agent, the command to install what is missing, and the ones available.
integrations_command() {
	local name hint part state marks incomplete=0 active=() available=()
	echo ""
	echo " ${REPO}agent integrations${RESET}  ${DIM}$(tilde "$INTEGRATIONS_FILE")${RESET}"

	while IFS= read -r name; do
		[[ -n "$name" ]] && active+=("$name")
	done < <(archive_integrations)

	if ((${#active[@]} == 0)); then
		echo "   ${DIM}no active integrations${RESET}"
	else
		printf '   %-20s %-10s %-8s %s\n' "" "program" "claude" "codex"
	fi
	for name in "${active[@]}"; do
		if ! integration_selected "$name"; then
			printf '   %s%-20s%s %s\n' "$TEXT" "$name" "$RESET" "${DIM}off on this computer${RESET}"
			continue
		fi
		if [[ " ${KNOWN_INTEGRATIONS[*]} " != *" $name "* ]]; then
			printf '   %s%-20s%s %s\n' "$TEXT" "$name" "$RESET" "${DIM}custom: hooks and files of the archive only${RESET}"
			continue
		fi
		marks=() state=ok
		for part in program claude codex; do
			marks+=("$(integration_part "$name" "$part")")
			[[ "${marks[-1]}" == missing ]] && state=missing
		done
		printf '   %s%-20s%s %s%10s%s%8s%s\n' "$TEXT" "$name" "$RESET" \
			"$(integration_mark "${marks[0]}")" "" "$(integration_mark "${marks[1]}")" "" "$(integration_mark "${marks[2]}")"
		if [[ "$state" == missing ]]; then
			incomplete=$((incomplete + 1))
			hint="$(read_list_file "$INTEGRATIONS_FILE" | awk -v n="$name" '$1 == n' | head -n 1 | sed -nE 's/^[^#]*#[[:space:]]*//p')"
			echo "     ${CMD}${hint:-see docs/agents.md to install it}${RESET}"
		fi
	done

	for name in "${KNOWN_INTEGRATIONS[@]}"; do
		[[ " ${active[*]} " == *" $name "* ]] || available+=("$name")
	done
	if ((${#available[@]})); then
		local joined="${available[*]}"
		echo ""
		echo " ${DIM}available, not active: ${joined// /, }${RESET}"
	fi
	echo ""
	echo "   ${GREEN}●${RESET} ${DIM}ok   ${RESET}${RED}○${RESET} ${DIM}missing   – not applicable or agent not installed${RESET}"
	((incomplete == 0))
}
