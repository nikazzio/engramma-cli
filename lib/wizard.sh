# shellcheck shell=bash

# The wizard only collects choices. The ordinary commands validate and apply the
# plan, so the guided and scripted paths share the same safety checks.
automatic_setup_wizard() {
	$IS_INTERACTIVE && [[ "$MODE" == run ]] &&
		[[ -z "$REQUESTED_AGENTS$REQUESTED_CLAUDE_MEMORY$REQUESTED_SESSION_START" ]] &&
		((${#WORKSPACES[@]} == 0)) && ! $EXPLICIT_ARCHIVE || return 1
	if ! $HAS_ARCHIVE; then
		[[ -z "$ARCHIVE_PATH" ]]
	else
		[[ -f "$GLOBAL_DIR/agents-defaults.txt" && ! -e "$(agent_profile_path "$ENGRAMMA_DIR")" ]]
	fi
}

wizard_stage() {
	local stage="$1" caption="$2" hint="$3" rule width="$OUTPUT_WIDTH"
	((width <= 70)) || width=70
	if ! $PLAIN; then
		if [[ "$ICON_SET" == ascii ]]; then printf -v rule '%*s' "$width" ''; rule="${rule// /-}"; else brand_rule rule "$width"; fi
		printf '\n%s%s%s\n' "$DIM" "$rule" "$RESET"
	fi
	printf '\n  %s%s. %s%s\n  %s%s%s\n\n' "$TITLE" "$stage" "$caption" "$RESET" "$DIM" "$hint" "$RESET"
}

wizard_option() {
	archive_options+=("$2")
	printf '   %s[%s]%s  %s\n' "$CYAN" "$1" "$RESET" "$2"
}

wizard_read() {
	printf '\n  %s>%s %s ' "$CYAN" "$RESET" "$1"
	IFS= read -r -u "$wizard_tty" wizard_answer || return 1
	[[ "$wizard_answer" != q ]]
}

wizard_appearance() {
	$PLAIN && return 0
	[[ -t 1 && -z "${ENGRAMMA_ICONS:-}" ]] || return 0
	local current choice default=2 set number=0
	current="$(config_value icons)"
	if [[ "$current" != auto ]] && ! $REQUESTED_WIZARD; then return 0; fi
	case "$current" in nerd) default=1 ;; ascii) default=3 ;; esac
	printf '\n%sTerminal appearance%s\nChoose a row with three clear, aligned symbols.\n\n' "$TITLE" "$RESET"
	for set in nerd unicode ascii; do
		load_icons "$set"
		number=$((number + 1))
		printf '  [%d]  %s%s%s Done    %s%s%s Warning    %s%s%s Error\n' \
			"$number" "$GREEN" "$ICON_OK" "$RESET" "$YELLOW" "$ICON_WARN" "$RESET" "$RED" "$ICON_ERR" "$RESET"
	done
	while wizard_read "Symbols [enter=$default, q cancel]"; do
		choice="${wizard_answer:-$default}"
		case "$choice" in
			1) wizard_icons=nerd ;;
			2) wizard_icons=unicode ;;
			3) wizard_icons=ascii ;;
			*) echo "Choose 1, 2 or 3."; continue ;;
		esac
		export ENGRAMMA_ICONS="$wizard_icons"
		load_icons
		printf '  %s Using %s symbols.\n' "$ICON_OK" "$wizard_icons"
		return 0
	done
	return 1
}

wizard_save_appearance() {
	[[ -n "$wizard_icons" ]] || return 0
	[[ "$(config_file_value icons)" != "$wizard_icons" ]] || return 0
	# In a subshell: the lock is released before the next question.
	(lock_config && config_file_set icons "$wizard_icons")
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
	local choice input archive_options=()
	wizard_stage 1 "Archive" "Where should this computer keep your private context?"
	if $HAS_ARCHIVE; then
		printf '   Selected archive: %s\n' "$(tilde "$ENGRAMMA_DIR")"
		wizard_option 1 "Use this archive"
		if [[ -e "$ARCHIVE_CONFIG_FILE" ]]; then
			echo "   To link another one, detach the saved archive with eng detach all."
		else
			wizard_option 2 "Link an existing directory"
			wizard_option 3 "Clone a private repository"
			wizard_option 4 "Create an empty archive"
		fi
	else
		[[ -z "$ARCHIVE_PATH" ]] || echo "   $ARCHIVE_ERROR"
		wizard_option 1 "Create an empty archive"
		wizard_option 2 "Link an existing directory"
		wizard_option 3 "Clone a private repository"
	fi

	if ! $PLAIN; then echo "   Type ? to choose with the arrow keys."; fi
	while wizard_read "Choice [1, q cancel]"; do
		if [[ "$wizard_answer" == '?' ]] && ! $PLAIN; then
			local index
			index="$("$PYTHON" "$LIB_DIR/terminal_picker.py" single Archive "" "${archive_options[@]}")" || continue
			wizard_answer=$((index + 1))
		fi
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
				local address="$wizard_answer" status=0
				# The preview changes nothing: no key, no agent, no network.
				[[ "$MODE" == dry ]] || wizard_check_remote "$address" || status=$?
				case "$status" in 1) return 1 ;; 2) continue ;; esac
				wizard_kind=remote
				wizard_source="$address"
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
		# A new or cloned archive proposes default_agents of eng config, memory off.
		wizard_agents="$(config_value default_agents)"
		[[ "$wizard_agents" != archive ]] || wizard_agents=none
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

wizard_multiselect() {
	local caption="$1" current="$2" i picked
	shift 2
	local options=("$@") defaults=() values=() indices=()
	for i in "${!options[@]}"; do
		if [[ "$current" == all || ",$current," == *",${options[i]},"* ]]; then defaults+=("$i"); fi
	done
	local IFS=,
	picked="$("$PYTHON" "$LIB_DIR/terminal_picker.py" multi "$caption" "${defaults[*]}" "${options[@]}")" || return 1
	IFS=' ' read -ra indices <<<"$picked"
	for i in "${indices[@]}"; do values+=("${options[i]}"); done
	wizard_answer="${values[*]:-none}"
}

wizard_choose_agents() {
	local agent state
	wizard_stage 2 "Agents" "Select the agents that should receive your project context."
	for agent in "${KNOWN_AGENTS[@]}"; do
		state="not installed"
		command -v "$agent" >/dev/null && state="installed"
		printf '   %-8s %s\n' "$agent" "$state"
	done
	echo "   Write the names separated by commas, or none."
	if ! $PLAIN; then echo "   Type ? for the keyboard menu (Space selects multiple agents)."; fi
	while wizard_read "Agents [$wizard_agents, b back, q cancel]"; do
		[[ "$wizard_answer" != b ]] || return 2
		if [[ "$wizard_answer" == '?' ]] && ! $PLAIN; then
			wizard_multiselect Agents "$wizard_agents" "${KNOWN_AGENTS[@]}" || continue
		fi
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
	wizard_stage 3 "Claude memory" "Choose whether project memories travel with your archive."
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

# The session-start hook of this computer: check is proposed unless a choice exists.
wizard_choose_session_start() {
	local default
	agent_in_list "$wizard_agents" claude || return 0
	default="${wizard_session_start:-$(config_value session_start)}"
	[[ "$default" != manual ]] || default=check
	wizard_stage 4 "Session start" "Choose what Engramma does when a Claude Code session starts on this computer."
	echo "   check   fetch the archive and tell Claude what is new or unsaved, without changing files"
	echo "   update  also download the archive and apply the shared settings"
	echo "   off     nothing: eng sync receives the archive when you run it"
	echo "   Only this computer: eng config set session_start <mode> changes it later."
	while wizard_read "Session start [check/update/off, enter=$default, b back, q cancel]"; do
		local answer="${wizard_answer:-$default}"
		case "${answer,,}" in
			check | update | off) wizard_session_start="${answer,,}"; return 0 ;;
			b) return 2 ;;
			*) echo "   Answer check, update or off." ;;
		esac
	done
	return 1
}

wizard_setup_command() {
	local memory="$wizard_memory"
	local -a invocation=("$wizard_program") options=()
	$PLAIN && options+=(--plain)
	[[ -z "$COLOR_FLAG" ]] || options+=(--color "$COLOR_FLAG")
	$VERBOSE && options+=(-v)
	agent_in_list "$wizard_agents" claude || memory=off
	options+=(--agents "$wizard_agents" --claude-memory "$memory")
	if agent_in_list "$wizard_agents" claude && [[ -n "$wizard_session_start" ]]; then
		options+=(--session-start "$wizard_session_start")
	fi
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
	wizard_stage 6 "Preview" "Review the destination and the choices below before applying."
	printf '   Archive: %s\n   Agents: %s\n   Claude memory: %s\n' "$(tilde "$wizard_destination")" "$wizard_agents" "$memory"
	if agent_in_list "$wizard_agents" claude && [[ -n "$wizard_session_start" ]]; then
		printf '   Session start: %s\n' "$wizard_session_start"
	fi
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
	wizard_stage 5 "Integrations" "Select the integrations you use on this computer."
	printf '   In the archive: %s\n' "${names[*]}"
	echo "   Write the ones active on this computer separated by commas, all or none."
	echo "   The others keep their hooks and files in the archive, for the other computers."
	if ! $PLAIN; then echo "   Type ? to select integrations with Space."; fi
	while wizard_read "Integrations [$default, b back, q cancel]"; do
		if [[ "$wizard_answer" == '?' ]] && ! $PLAIN; then
			wizard_multiselect Integrations "$default" "${names[@]}" || continue
		fi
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
	wizard_stage 7 "First workspace" "Pick a workspace to bring onto this computer."
	printf '   Available: %s\n' "${list[*]}"
	echo "   Sync can clone or update the repos and push notes and memory to the archive remote."
	if ! $PLAIN; then echo "   Type ? to search workspaces with the keyboard."; fi
	while wizard_read "Workspace to sync [enter to skip]"; do
		if [[ "$wizard_answer" == '?' ]] && ! $PLAIN; then
			local index
			index="$("$PYTHON" "$LIB_DIR/terminal_picker.py" single Workspace "" "${list[@]}")" || continue
			wizard_answer="${list[index]}"
		fi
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

# The Git identity signs the commits of the archive: without it the first save
# fails. The wizard only shows how to set it.
wizard_check_identity() {
	local name email context=/
	# Read where the archive commits are made: in the archive when it is a Git
	# repository, otherwise outside any repository, not where setup was started.
	[[ -n "$wizard_destination" && -d "$wizard_destination/.git" ]] && context="$wizard_destination"
	name="$(git -C "$context" config --get user.name 2>/dev/null)"
	email="$(git -C "$context" config --get user.email 2>/dev/null)"
	if [[ -n "$name" && -n "$email" ]]; then
		printf '   Git identity: %s <%s>\n' "$name" "$email"
		return 0
	fi
	printf '   %s%s%s Git identity missing: the archive commits need it. Set it in another terminal:\n' "$YELLOW" "$ICON_WARN" "$RESET"
	[[ -n "$name" ]] || printf '      %sgit config --global user.name "Your Name"%s\n' "$CMD" "$RESET"
	[[ -n "$email" ]] || printf '      %sgit config --global user.email you@example.com%s\n' "$CMD" "$RESET"
	return 0
}

# The page where a public key is registered, for the hosts that have one.
ssh_keys_page() {
	case "${1#*@}" in
		github.com) echo "https://github.com/settings/keys" ;;
		gitlab.com) echo "https://gitlab.com/-/user_settings/ssh_keys" ;;
		bitbucket.org) echo "https://bitbucket.org/account/settings/ssh-keys/" ;;
		*) echo "the SSH keys page of your account on ${1#*@}" ;;
	esac
}

# Before cloning over SSH: a key exists and is loaded in an agent. Offers to
# create the key and to load it; an agent started here lasts for this setup,
# enough for the clone. Leaves the public keys in WIZARD_PUBLIC_KEYS.
wizard_prepare_ssh() {
	local agent_status=0
	load_ssh_agent
	mapfile -t WIZARD_PUBLIC_KEYS < <(compgen -G "$HOME/.ssh/id_*.pub")
	if ((${#WIZARD_PUBLIC_KEYS[@]} == 0)); then
		echo "   No SSH key in ~/.ssh: the private archive is cloned over SSH."
		wizard_read "Create one now with ssh-keygen -t ed25519? [Y/n, q cancel]" || return 1
		if [[ -z "$wizard_answer" || "${wizard_answer,,}" == y || "${wizard_answer,,}" == yes ]]; then
			[[ -d "$HOME/.ssh" ]] || mkdir -m 700 "$HOME/.ssh"
			ssh-keygen -t ed25519 -f "$HOME/.ssh/id_ed25519" \
				-C "$(git config --get user.email 2>/dev/null || echo "$USER@$(hostname -s)")" <&"$wizard_tty" ||
				echo "   ssh-keygen did not create the key."
			mapfile -t WIZARD_PUBLIC_KEYS < <(compgen -G "$HOME/.ssh/id_*.pub")
		fi
	fi
	((${#WIZARD_PUBLIC_KEYS[@]})) || return 0
	ssh_agent_has_keys && return 0
	ssh-add -l >/dev/null 2>&1 || agent_status=$?
	# 2: no agent to talk to. 1: an agent without keys.
	if ((agent_status == 2)); then
		eval "$(ssh-agent -s)" >/dev/null
		WIZARD_AGENT_PID="${SSH_AGENT_PID:-}"
	fi
	echo "   The SSH agent holds no key: a key protected by a passphrase cannot be used without it."
	wizard_read "Load your key now (ssh-add asks for its passphrase)? [Y/n, q cancel]" || return 1
	if [[ -z "$wizard_answer" || "${wizard_answer,,}" == y || "${wizard_answer,,}" == yes ]]; then
		ssh-add <&"$wizard_tty" || echo "   ssh-add did not load the key."
	fi
	return 0
}

# The pages where Git hosts publish the fingerprints of their SSH host keys.
host_fingerprints_page() {
	case "$1" in
		github.com) echo "https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/githubs-ssh-key-fingerprints" ;;
		gitlab.com) echo "https://docs.gitlab.com/user/gitlab_com/#ssh-host-keys-fingerprints" ;;
		bitbucket.org) echo "https://support.atlassian.com/bitbucket-cloud/docs/configure-ssh-and-two-step-verification/" ;;
		*) echo "the documentation of $1" ;;
	esac
}

# A host never seen by SSH on this computer: its key fingerprints are shown to
# compare with the ones the host publishes, and added to known_hosts only when
# the user confirms. Without that, batch mode refuses the host.
wizard_trust_host() {
	local host="$1" port="$2" name="$1" scanned fingerprints
	[[ -z "$port" ]] || name="[$host]:$port"
	ssh-keygen -F "$name" >/dev/null 2>&1 && return 0
	scanned="$(ssh-keyscan ${port:+-p "$port"} -T 10 "$host" 2>/dev/null)"
	[[ -n "$scanned" ]] || return 0
	fingerprints="$(ssh-keygen -lf - <<<"$scanned" 2>/dev/null | awk '{ print "      " $2 " (" $NF ")" }')"
	echo "   SSH has never connected to $host from this computer. Its keys:"
	echo "$fingerprints"
	echo "   Compare them with $(host_fingerprints_page "$host")."
	wizard_read "Do they match? Trust $host and add it to ~/.ssh/known_hosts? [y/N, q cancel]" || return 1
	[[ "${wizard_answer,,}" == y || "${wizard_answer,,}" == yes ]] || return 0
	[[ -d "$HOME/.ssh" ]] || mkdir -m 700 "$HOME/.ssh"
	printf '%s\n' "$scanned" >>"$HOME/.ssh/known_hosts"
	echo "   $host added to ~/.ssh/known_hosts."
}

# Whether the archive answers, with git ls-remote and no prompts. On failure:
# the public keys to register and where, then check again, back or continue.
# Returns 1 to cancel, 2 to go back.
wizard_check_remote() {
	local address="$1" host port="" output key
	host="$(ssh_host_of_url "$address")"
	# ssh://[user@]host[:port]/path is an SSH address too.
	if [[ -z "$host" && "$address" =~ ^ssh://([^/@]+@)?([^/:]+)(:([0-9]+))?/ ]]; then
		host="${BASH_REMATCH[1]}${BASH_REMATCH[2]}" port="${BASH_REMATCH[4]}"
	fi
	WIZARD_PUBLIC_KEYS=()
	if [[ -n "$host" ]]; then
		echo "   SSH changes you approve now take effect immediately, even if you cancel setup."
		wizard_prepare_ssh || return 1
		wizard_trust_host "${host#*@}" "$port" || return 1
	fi
	while :; do
		echo "   Checking access to $address..."
		if output="$(GIT_SSH_COMMAND="ssh -o BatchMode=yes -o ConnectTimeout=10" GIT_TERMINAL_PROMPT=0 \
			timeout 30 git ls-remote "$address" HEAD 2>&1 </dev/null)"; then
			printf '   %s%s%s The archive answers.\n' "$GREEN" "$ICON_OK" "$RESET"
			return 0
		fi
		printf '   %s%s%s Cannot read the archive: %s\n' "$RED" "$ICON_ERR" "$RESET" "$(grep -v '^[[:space:]]*$' <<<"$output" | tail -n 1)"
		if [[ -n "$host" ]] && ((${#WIZARD_PUBLIC_KEYS[@]})); then
			echo "   If the key is new, register it in $(ssh_keys_page "$host"):"
			for key in "${WIZARD_PUBLIC_KEYS[@]}"; do
				printf '      %s\n' "$(cat "$key")"
			done
		fi
		wizard_read "[r check again, b back, c continue anyway, q cancel]" || return 1
		case "${wizard_answer,,}" in
			b) return 2 ;;
			c) return 0 ;;
		esac
	done
}

# The steps left after the setup.
wizard_next_steps() {
	local workspace names=()
	for workspace in "$wizard_destination"/workspaces/*/; do
		[[ -d "$workspace" ]] && names+=("$(basename "$workspace")")
	done
	printf '\n%sNext steps%s\n' "$TITLE" "$RESET"
	printf '   %s%-28s%s %s\n' "$CMD" "eng check" "$RESET" "what is left to fix on this computer"
	printf '   %s%-28s%s %s\n' "$CMD" "eng tools install global" "$RESET" "the programs of the archive, through mise"
	if ((${#names[@]})); then
		printf '   %s%-28s%s %s\n' "$CMD" "eng sync <workspace>" "$RESET" "clone and link a workspace: ${names[*]}"
	fi
	return 0
}

run_setup_wizard() (
	local wizard_tty wizard_answer="" wizard_program="$PROGRAM_DIR/bin/sync.sh"
	local wizard_kind="" wizard_source="" wizard_destination="" wizard_agents=none wizard_memory=off wizard_integrations=""
	local wizard_session_start=""
	local step=archive result wizard_icons=""
	if ! { exec {wizard_tty}<>/dev/tty; } 2>/dev/null; then
		say_fail "the guided setup needs an interactive terminal"
		return 2
	fi
	printf '\n  %s  %sEngramma guided setup%s\n' "$(brand engramma)" "$TITLE" "$RESET"
	printf '  %sEnter accepts the default. Type q to cancel.%s\n' "$DIM" "$RESET"
	wizard_appearance || { echo "Setup cancelled."; return 0; }
	# An SSH agent started by the wizard holds keys only for this setup.
	trap '[[ -z "${WIZARD_AGENT_PID:-}" ]] || kill "$WIZARD_AGENT_PID" 2>/dev/null' EXIT
	trap 'exit 130' INT TERM
	while :; do
		case "$step" in
			archive)
				wizard_archive
				case $? in 0) wizard_check_identity; step=agents ;; 2) return 1 ;; *) break ;; esac
				;;
			agents)
				wizard_choose_agents
				case $? in 0) step=memory ;; 2) step=archive ;; *) break ;; esac
				;;
			memory)
				wizard_choose_memory
				case $? in 0) step=session ;; 2) step=agents ;; *) break ;; esac
				;;
			session)
				wizard_choose_session_start
				case $? in 0) step=integrations ;; 2) step=memory ;; *) break ;; esac
				;;
			integrations)
				wizard_choose_integrations
				case $? in
					0) step=review ;;
					2) if agent_in_list "$wizard_agents" claude; then step=session; else step=agents; fi ;;
					*) break ;;
				esac
				;;
			review)
				wizard_preview
				result=$?
				[[ "$MODE" != dry ]] || return "$result"
				if ((result > 1)); then return "$result"; fi
				echo ""
				echo "The archive and workstation setup shown above has not been applied."
				while wizard_read "Apply the setup? [y apply, e edit, N cancel]"; do
					case "${wizard_answer,,}" in
						y | yes)
							if [[ "$wizard_kind" == new ]]; then "$wizard_program" init "$wizard_destination" || return; fi
							wizard_setup_command apply || return
							wizard_save_appearance || { say_fail "Could not save terminal appearance."; return 1; }
							local offered=0
							wizard_offer_workspace || offered=$?
							wizard_next_steps
							return "$offered"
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
