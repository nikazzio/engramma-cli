# shellcheck shell=bash

KNOWN_AGENTS=(claude codex copilot)
COPILOT_HOME_DIR="${COPILOT_HOME:-$HOME/.copilot}"
ACTIVE_AGENTS=claude
CLAUDE_MEMORY=on
EXPLICIT_AGENTS=false
AGENT_PROFILE=""

valid_agent_list() {
	local agent seen=, members=()
	[[ "$1" == none ]] && return 0
	[[ "$1" =~ ^(claude|codex|copilot)(,(claude|codex|copilot))*$ ]] || return 1
	IFS=, read -ra members <<<"$1"
	for agent in "${members[@]}"; do
		[[ "$seen" != *",$agent,"* ]] || return 1
		seen+="$agent,"
	done
}

agent_in_list() {
	[[ ",$1," == *",$2,"* ]]
}

agent_enabled() {
	if $EXPLICIT_AGENTS; then
		agent_in_list "$ACTIVE_AGENTS" "$1"
		return
	fi
	case "$1" in
		claude) return 0 ;;
		codex) is_global_requirement codex && command -v codex >/dev/null ;;
		*) return 1 ;;
	esac
}

agent_requirement_enabled() {
	$EXPLICIT_AGENTS || return 0
	case "$1" in
		claude | codex | copilot) agent_enabled "$1" ;;
		*) return 0 ;;
	esac
}

agent_profile_path() {
	local key
	key="$(printf '%s' "$1" | sha256sum)" || return 1
	printf '%s/%s\n' "${XDG_CONFIG_HOME:-$HOME/.config}/engramma/agent-profiles" "${key%% *}"
}

load_agent_profile() {
	local source entries=() extra=""
	AGENT_PROFILE="$(agent_profile_path "$ENGRAMMA_DIR")" || return 1
	source="$AGENT_PROFILE"
	if [[ ! -e "$source" ]]; then
		source="$GLOBAL_DIR/agents-defaults.txt"
		# default_agents in eng config replaces the agents of the archive defaults.
		local configured
		configured="$(config_value default_agents)"
		if [[ "$configured" != archive ]]; then
			ACTIVE_AGENTS="$configured"
			if [[ -e "$source" ]] && mapfile -t entries <"$source" && ((${#entries[@]} == 1)); then
				read -r _ CLAUDE_MEMORY _ <<<"${entries[0]}"
			fi
			[[ "$CLAUDE_MEMORY" =~ ^(on|off)$ ]] || CLAUDE_MEMORY=on
			agent_in_list "$ACTIVE_AGENTS" claude || CLAUDE_MEMORY=off
			EXPLICIT_AGENTS=true
			return 0
		fi
		[[ -e "$source" ]] || return 0
	fi
	if ! mapfile -t entries <"$source" || ((${#entries[@]} != 1)); then
		say_fail "cannot read the agent selection in $source"
		return 1
	fi
	read -r ACTIVE_AGENTS CLAUDE_MEMORY extra <<<"${entries[0]}"
	if ! valid_agent_list "$ACTIVE_AGENTS" ||
		[[ -n "$extra" || ! "$CLAUDE_MEMORY" =~ ^(on|off)$ ]] ||
		{ [[ "$CLAUDE_MEMORY" == on ]] && ! agent_in_list "$ACTIVE_AGENTS" claude; }; then
		say_fail "invalid agent selection in $source"
		return 1
	fi
	EXPLICIT_AGENTS=true
}

save_agent_profile() (
	local before
	lock_config || return 1
	before="$(installation_fingerprint "$AGENT_PROFILE")" || return 1
	write_file_atomically "$AGENT_PROFILE" "$before" printf '%s %s\n' "$1" "$2"
)

resolve_agent_request() {
	NEXT_AGENTS="$ACTIVE_AGENTS"
	if [[ -n "$REQUESTED_AGENTS" ]]; then
		NEXT_AGENTS="$REQUESTED_AGENTS"
	elif ! $EXPLICIT_AGENTS && agent_enabled codex; then
		NEXT_AGENTS+=,codex
	fi
	NEXT_CLAUDE_MEMORY="${REQUESTED_CLAUDE_MEMORY:-$CLAUDE_MEMORY}"
	if ! agent_in_list "$NEXT_AGENTS" claude; then
		[[ "$REQUESTED_CLAUDE_MEMORY" != on ]] || fail_usage "To sync memory, also select Claude"
		NEXT_CLAUDE_MEMORY=off
	fi
}

apply_agent_request() {
	local agent before="$PROBLEM_COUNT"
	block "agent selection" "this computer"
	for agent in "${KNOWN_AGENTS[@]}"; do
		if agent_enabled "$agent" && ! agent_in_list "$NEXT_AGENTS" "$agent"; then
			detach_agent_configuration "$agent"
		fi
	done
	if [[ "$NEXT_AGENTS" == none && "$ACTIVE_AGENTS" != none ]]; then
		detach_workspace_agent_files shared
	elif [[ "$NEXT_AGENTS" == claude ]] && { agent_enabled codex || agent_enabled copilot; }; then
		detach_workspace_agent_files context
	fi
	if [[ "$CLAUDE_MEMORY" == on && "$NEXT_CLAUDE_MEMORY" == off ]]; then
		detach_archive_memories
	fi
	((PROBLEM_COUNT == before)) || return 1
	if [[ "$MODE" == dry ]]; then
		would "would save the selection for this computer"
	elif ! save_agent_profile "$NEXT_AGENTS" "$NEXT_CLAUDE_MEMORY"; then
		problem "cannot save the agent selection"
		return 1
	else
		ok "selection saved for this computer"
	fi
	ACTIVE_AGENTS="$NEXT_AGENTS"
	CLAUDE_MEMORY="$NEXT_CLAUDE_MEMORY"
	EXPLICIT_AGENTS=true
}

agents_command() {
	local agent mark status
	command_title agents
	for agent in "${KNOWN_AGENTS[@]}"; do
		if agent_enabled "$agent"; then
			mark="${GREEN}$ICON_ON${RESET}" status="active"
			command -v "$agent" >/dev/null || status+=" · program to install"
		else
			mark="${DIM}$ICON_OFF${RESET}" status="disabled"
		fi
		printf '   %s %s%-8s%s %s\n' "$mark" "$TEXT" "$agent" "$RESET" "${DIM}$status${RESET}"
	done
	if [[ "$CLAUDE_MEMORY" == on ]]; then
		echo "   ${DIM}Claude memory: synced for managed workspaces${RESET}"
	else
		echo "   ${DIM}Claude memory: sync disabled${RESET}"
	fi
	echo "   ${DIM}Codex memory: not synced · Copilot memory: managed by GitHub${RESET}"
	echo "   ${DIM}change:${RESET} ${CMD}eng setup --agents claude,codex,copilot --claude-memory off${RESET}"
}

# Recognize explicit placeholders, private configuration directories and the
# agent-specific source namespaces in older archives.
global_link_agent() {
	local source="$1" destination="$2"
	case "$destination" in
		"$CLAUDE_HOME" | "$CLAUDE_HOME/"* | "$HOME/.claude.json") echo claude ;;
		"$CODEX_HOME_DIR" | "$CODEX_HOME_DIR/"* | "$CODEX_SKILLS_DIR/"*) echo codex ;;
		"$COPILOT_HOME_DIR" | "$COPILOT_HOME_DIR/"*) echo copilot ;;
		*)
			case "$source" in
				claude/* | codex/* | copilot/*) echo "${source%%/*}" ;;
			esac
			;;
	esac
}

# A links.txt entry applies here when its agent is selected and its @integration,
# if any (the words after the destination), is active on this computer.
global_link_enabled() {
	local agent integration
	integration="$(link_integration "${@:3}")"
	[[ -z "$integration" ]] || integration_enabled "$integration" || return 1
	$EXPLICIT_AGENTS || return 0
	agent="$(global_link_agent "$1" "$2")"
	[[ -z "$agent" ]] || agent_enabled "$agent"
}

check_selected_agent() {
	$EXPLICIT_AGENTS || return 0
	local agent="$1" help hint
	command -v "$agent" >/dev/null && return 0
	hint="$(global_requirement_hint "$agent")"
	keep_off_log "$hint"
	offer_install "$agent" "$hint" && return 0
	case "$agent" in
		claude) help=https://code.claude.com/docs/en/setup ;;
		codex) help=https://github.com/openai/codex ;;
		copilot) help=https://docs.github.com/copilot/how-tos/copilot-cli/install-copilot-cli ;;
	esac
	problem "$agent selected, program missing"
	fix_with 10 "Install $agent: $help"
}

print_managed_context_instructions() {
	echo 'Before working in a repository, follow the repository team instructions. Also read .engramma-workspace.md and .engramma-notes.md if they are present in its root. They contain the workspace rules and the personal notes, respectively.'
}

shared_agent_rules() {
	if [[ -f "$GLOBAL_DIR/AGENTS.md" ]]; then
		echo "$GLOBAL_DIR/AGENTS.md"
	else
		# shellcheck disable=SC2016 # Compare the literal placeholder in links.txt.
		global_source_for '${CLAUDE_HOME}/CLAUDE.md'
	fi
}
