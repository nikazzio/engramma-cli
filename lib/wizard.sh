# shellcheck shell=bash

# The wizard only collects choices. The ordinary commands validate and apply the
# plan, so the guided and scripted paths share the same safety checks.
automatic_setup_wizard() {
	$IS_INTERACTIVE && [[ "$MODE" == run ]] &&
		[[ -z "$REQUESTED_AGENTS$REQUESTED_CLAUDE_MEMORY" ]] &&
		((${#WORKSPACES[@]} == 0)) && ! $EXPLICIT_ARCHIVE || return 1
	if ! $HAS_ARCHIVE; then
		[[ -z "$ARCHIVE_PATH" ]]
	else
		[[ -f "$GLOBAL_DIR/agents-defaults.txt" && ! -e "$(agent_profile_path "$ENGRAMMA_DIR")" ]]
	fi
}

wizard_read() {
	printf '%s ' "$1"
	IFS= read -r -u "$wizard_tty" wizard_answer || return 1
	[[ "$wizard_answer" != q ]]
}

wizard_profile_defaults() {
	local ENGRAMMA_DIR="$1" GLOBAL_DIR="$1/global"
	# shellcheck disable=SC2034 # Scoped to the called profile helpers.
	local GLOBAL_REQUIRES_FILE="$1/global/requires.txt" AGENT_PROFILE=""
	local ACTIVE_AGENTS=claude CLAUDE_MEMORY=on EXPLICIT_AGENTS=false
	load_agent_profile || return 1
	wizard_agents="$ACTIVE_AGENTS"
	if ! $EXPLICIT_AGENTS && agent_enabled codex; then wizard_agents+=,codex; fi
	wizard_memory="$CLAUDE_MEMORY"
}

wizard_archive() {
	local choice input
	printf '\n%s\n' "1. Archive"
	if $HAS_ARCHIVE; then
		printf '   Selected archive: %s\n' "$(tilde "$ENGRAMMA_DIR")"
		echo "   [1] Use this archive"
		if [[ -e "$ARCHIVE_CONFIG_FILE" ]]; then
			echo "   To link another one, detach the saved archive with eng detach all."
		else
			echo "   [2] Link a directory   [3] Clone a private repository   [4] Create an archive"
		fi
	else
		[[ -z "$ARCHIVE_PATH" ]] || echo "   $ARCHIVE_ERROR"
		echo "   [1] Create an archive   [2] Link a directory   [3] Clone a private repository"
	fi

	while wizard_read "Choice [1, q cancel]"; do
		choice="${wizard_answer:-1}"
		if $HAS_ARCHIVE && [[ "$choice" == 1 ]]; then
			wizard_kind=reuse
			wizard_destination="$ENGRAMMA_DIR"
			wizard_source=""
			wizard_profile_defaults "$wizard_destination" || return 2
			return 0
		fi
		if $HAS_ARCHIVE && [[ -e "$ARCHIVE_CONFIG_FILE" ]]; then
			echo "   Choose 1 to use the selected archive."
			continue
		fi
		case "$choice" in
			1 | 4)
				if [[ "$choice" == 4 ]] && ! $HAS_ARCHIVE; then
					echo "   Choose one of the menu items."
					continue
				fi
				wizard_read "Directory to create [$(tilde "$DEFAULT_ARCHIVE_DIR"), b back, q cancel]" || return 1
				[[ "$wizard_answer" != b ]] || continue
				wizard_kind=new
				wizard_source=""
				input="${wizard_answer:-$DEFAULT_ARCHIVE_DIR}"
				;;
			2)
				wizard_read "Archive directory [b back, q cancel]" || return 1
				[[ "$wizard_answer" != b ]] || continue
				wizard_kind=local
				wizard_source=""
				input="$wizard_answer"
				;;
			3)
				wizard_read "Git address of the private repository [b back, q cancel]" || return 1
				[[ "$wizard_answer" != b ]] || continue
				if ! is_git_address "$wizard_answer"; then
					echo "   Enter a Git address, for example git@github.com:account/archive.git."
					continue
				fi
				wizard_kind=remote
				wizard_source="$wizard_answer"
				wizard_read "Destination directory [$(tilde "$DEFAULT_ARCHIVE_DIR"), b back, q cancel]" || return 1
				[[ "$wizard_answer" != b ]] || continue
				input="${wizard_answer:-$DEFAULT_ARCHIVE_DIR}"
				;;
			*) echo "   Choose one of the menu items."; continue ;;
		esac
		[[ -n "$input" ]] || { echo "   Enter the archive directory."; continue; }
		case "$input" in
			\~/*) input="$HOME/${input:2}" ;;
			/*) ;;
			*) echo "   Write a full path: one starting with / or with ~/."; continue ;;
		esac
		wizard_destination="$(realpath -m -- "$input")" || continue
		check_saved_archive "$wizard_destination" || continue
		wizard_agents=none
		wizard_memory=off
		if [[ "$wizard_kind" == local ]]; then
			"$wizard_program" --data-dir "$wizard_destination" --print-data-dir >/dev/null || continue
			wizard_profile_defaults "$wizard_destination" || continue
		elif ! is_free_folder "$wizard_destination"; then
			echo "   The directory exists and is not empty. Choose another destination."
			continue
		fi
		return 0
	done
	return 1
}

wizard_choose_agents() {
	local agent state
	printf '\n%s\n' "2. Agents"
	for agent in "${KNOWN_AGENTS[@]}"; do
		state="not installed"
		command -v "$agent" >/dev/null && state="installed"
		printf '   %-8s %s\n' "$agent" "$state"
	done
	echo "   Write the names separated by commas, or none."
	while wizard_read "Agents [$wizard_agents, b back, q cancel]"; do
		[[ "$wizard_answer" != b ]] || return 2
		wizard_answer="${wizard_answer//[[:space:]]/}"
		wizard_answer="${wizard_answer:-$wizard_agents}"
		if valid_agent_list "$wizard_answer"; then
			wizard_agents="$wizard_answer"
			return 0
		fi
		echo "   '$wizard_answer' is not valid: write claude, codex or copilot once each, separated by commas, or none."
	done
	return 1
}

wizard_choose_memory() {
	local default=N
	agent_in_list "$wizard_agents" claude || return 0
	[[ "$wizard_memory" != on ]] || default=Y
	printf '\n%s\n' "3. Claude memory"
	echo "   You can keep in the private archive the memories Claude writes for your projects."
	while wizard_read "Sync the memory? [y/n, enter=$default, b back, q cancel]"; do
		local answer="${wizard_answer:-$default}"
		case "${answer,,}" in
			y | yes) wizard_memory=on; return 0 ;;
			n | no) wizard_memory=off; return 0 ;;
			b) return 2 ;;
			*) echo "   Answer y or n." ;;
		esac
	done
	return 1
}

wizard_setup_command() {
	local memory="$wizard_memory"
	local -a invocation=("$wizard_program") options=()
	$PLAIN && options+=(--plain)
	$VERBOSE && options+=(-v)
	agent_in_list "$wizard_agents" claude || memory=off
	options+=(--agents "$wizard_agents" --claude-memory "$memory")
	[[ -z "$wizard_integrations" ]] || options+=(--integrations "$wizard_integrations")
	case "$wizard_kind" in
		remote) invocation+=(setup "$wizard_source" "$wizard_destination") ;;
		local) invocation+=(setup "$wizard_destination") ;;
		reuse)
			$ARCHIVE_LEGACY || invocation+=(--data-dir "$wizard_destination")
			invocation+=(setup)
			;;
		new) invocation+=(--data-dir "$wizard_destination" setup) ;;
	esac
	if [[ "$1" == preview ]]; then
		ENGRAMMA_LOG_FILE=/dev/null "${invocation[@]}" "${options[@]}" --non-interactive --dry-run
	else
		"${invocation[@]}" "${options[@]}"
	fi
}

wizard_preview() {
	local memory="off"
	if agent_in_list "$wizard_agents" claude && [[ "$wizard_memory" == on ]]; then memory="on"; fi
	printf '\n%s\n' "5. Preview: nothing has been changed yet"
	printf '   Archive: %s\n   Agents: %s\n   Claude memory: %s\n' "$(tilde "$wizard_destination")" "$wizard_agents" "$memory"
	[[ -z "$wizard_integrations" ]] || printf '   Integrations: %s\n' "$wizard_integrations"
	case "$wizard_kind" in
		new)
			"$wizard_program" init "$wizard_destination" --dry-run || return
			echo "   Then I would link the eng command, check Git and mise, and prepare the chosen agents."
			;;
		remote)
			echo "   After the clone Engramma can check the archive and computer files."
			wizard_setup_command preview
			;;
		*) wizard_setup_command preview ;;
	esac
}

# The integrations of an archive already on this computer, active here or not.
# A cloned or new archive keeps them all: eng setup --integrations changes it later.
wizard_choose_integrations() {
	local file="$wizard_destination/global/integrations.txt" names=() name default=all entry valid
	wizard_integrations=""
	[[ "$wizard_kind" == reuse || "$wizard_kind" == local ]] || return 0
	mapfile -t names < <(read_list_entries "$file" | awk '{ print $1 }')
	((${#names[@]})) || return 0
	local profile
	profile="$(integration_profile_path "$wizard_destination")" || return 1
	if [[ -f "$profile" ]]; then default="$(head -n 1 "$profile")"; fi
	printf '\n%s\n' "4. Integrations"
	printf '   In the archive: %s\n' "${names[*]}"
	echo "   Write the ones active on this computer separated by commas, all or none."
	echo "   The others keep their hooks and files in the archive, for the other computers."
	while wizard_read "Integrations [$default, b back, q cancel]"; do
		[[ "$wizard_answer" != b ]] || return 2
		wizard_answer="${wizard_answer//[[:space:]]/}"
		wizard_answer="${wizard_answer:-$default}"
		valid=false
		if valid_integration_selection "$wizard_answer"; then
			valid=true
			if [[ "$wizard_answer" != all && "$wizard_answer" != none ]]; then
				IFS=, read -ra entry <<<"$wizard_answer"
				for name in "${entry[@]}"; do
					[[ " ${names[*]} " == *" $name "* ]] || valid=false
				done
			fi
		fi
		if $valid; then
			wizard_integrations="$wizard_answer"
			return 0
		fi
		echo "   Choose from ${names[*]}, all or none."
	done
	return 1
}

wizard_offer_workspace() {
	local ENGRAMMA_DIR="$wizard_destination" workspace candidate list=()
	[[ "$wizard_kind" != new ]] || return 0
	for candidate in "$ENGRAMMA_DIR"/workspaces/*/; do
		workspace="${candidate%/}"; workspace="${workspace##*/}"
		[[ " $RESERVED_NAMES " != *" $workspace "* ]] && is_workspace "$workspace" && list+=("$workspace")
	done
	((${#list[@]})) || return 0
	printf '\n%s\n' "6. First workspace"
	printf '   Available: %s\n' "${list[*]}"
	echo "   Sync can clone or update the repos and push notes and memory to the archive remote."
	while wizard_read "Workspace to sync [enter to skip]"; do
		[[ -n "$wizard_answer" ]] || return 0
		if [[ " ${list[*]} " == *" $wizard_answer "* ]] && is_workspace "$wizard_answer"; then
			local -a invocation=("$wizard_program")
			if [[ "$wizard_kind" != reuse ]] || ! $ARCHIVE_LEGACY; then
				invocation+=(--data-dir "$wizard_destination")
			fi
			invocation+=(sync "$wizard_answer")
			$PLAIN && invocation+=(--plain)
			$VERBOSE && invocation+=(-v)
			"${invocation[@]}"
			return
		fi
		echo "   Choose a workspace from the list."
	done
	return 0
}

run_setup_wizard() (
	local wizard_tty wizard_answer="" wizard_program="$PROGRAM_DIR/bin/sync.sh"
	local wizard_kind="" wizard_source="" wizard_destination="" wizard_agents=none wizard_memory=off wizard_integrations=""
	local step=archive result
	if ! { exec {wizard_tty}<>/dev/tty; } 2>/dev/null; then
		say_fail "the guided setup needs an interactive terminal"
		return 2
	fi
	echo "Engramma guided setup"
	while :; do
		case "$step" in
			archive)
				wizard_archive
				case $? in 0) step=agents ;; 2) return 1 ;; *) break ;; esac
				;;
			agents)
				wizard_choose_agents
				case $? in 0) step=memory ;; 2) step=archive ;; *) break ;; esac
				;;
			memory)
				wizard_choose_memory
				case $? in 0) step=integrations ;; 2) step=agents ;; *) break ;; esac
				;;
			integrations)
				wizard_choose_integrations
				case $? in
					0) step=review ;;
					2) if agent_in_list "$wizard_agents" claude; then step=memory; else step=agents; fi ;;
					*) break ;;
				esac
				;;
			review)
				wizard_preview
				result=$?
				[[ "$MODE" != dry ]] || return "$result"
				if ((result > 1)); then return "$result"; fi
				echo ""
				echo "Nothing has been changed yet: the lines above are a preview."
				while wizard_read "Apply the setup? [y apply, e edit, N cancel]"; do
					case "${wizard_answer,,}" in
						y | yes)
							if [[ "$wizard_kind" == new ]]; then "$wizard_program" init "$wizard_destination" || return; fi
							wizard_setup_command apply || return
							wizard_offer_workspace
							return
							;;
						e | edit) step=agents; break ;;
						"" | n | no) break 2 ;;
						*) echo "   Answer y, e or n." ;;
					esac
				done
				[[ "$step" == agents ]] || break
				;;
		esac
	done
	echo "Setup cancelled."
	return 0
)
