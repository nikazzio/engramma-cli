# shellcheck shell=bash
# shellcheck disable=SC2153 # FILE, REF, CMD and the other colors come from lib/theme.sh

SSH_CHECK_TIMEOUT_SECONDS=15

is_wsl() {
	grep -qi microsoft /proc/version 2>/dev/null
}

hosts_files_to_check() {
	if [[ -n "${ENGRAMMA_HOSTS_FILE:-}" ]]; then
		echo "$ENGRAMMA_HOSTS_FILE"
	elif is_wsl; then
		echo "/mnt/c/Windows/System32/drivers/etc/hosts"
	else
		echo "/etc/hosts"
	fi
}

required_commands() {
	{
		echo git
		read_list_file "$WORKSPACE_NOTES_DIR/requires.txt" | awk '{ print $1, ($2 == "optional" ? "optional" : "") }'
	} | awk '!seen[$1]++'
}

check_commands() {
	local command optional
	while read -r command optional; do
		if command -v "$command" >/dev/null; then
			fine "${REF}$command${RESET}"
		elif [[ "$optional" == optional ]]; then
			fine "${REF}$command${RESET} missing, optional"
		else
			problem "${REF}$command${RESET} not installed"
		fi
	done < <(required_commands)
}

check_node_version() {
	local name repo required version installed mise="" versions i=0
	local -a names=() requireds=() pids=()
	[[ -z "${ENGRAMMA_NO_MISE:-}" ]] && mise="$(command -v mise || true)"
	while read -r name _; do
		repo="$WORKSPACE_DIR/$name"
		[[ -f "$repo/.nvmrc" ]] || continue
		required="$(sed -nE 's/^[[:space:]]*v?([0-9]+).*/\1/p' "$repo/.nvmrc" | head -n 1)"
		[[ -n "$required" ]] || continue
		names+=("$name") requireds+=("$required")
	done < <(selected_repo_entries)
	((${#names[@]})) || return 0

	# Each "node --version" through mise takes a fraction of a second: read them
	# all at once, then report in the order of the repo list.
	versions="$(mktemp -d)" || return 0
	for name in "${names[@]}"; do
		(
			cd "$WORKSPACE_DIR/$name" || exit 0
			if [[ -n "$mise" ]]; then "$mise" exec -- node --version; else node --version; fi
		) >"$versions/$i" 2>/dev/null &
		pids+=("$!")
		i=$((i + 1))
	done
	# Only these readers: other background jobs (progress, repo jobs) keep running.
	wait "${pids[@]}"

	for i in "${!names[@]}"; do
		name="${names[i]}" required="${requireds[i]}" repo="$WORKSPACE_DIR/${names[i]}"
		version="$(cat -- "$versions/$i" 2>/dev/null)" || version=""
		installed="$(sed -nE 's/^v([0-9]+).*/\1/p' <<<"$version")"
		if [[ "$required" == "$installed" ]]; then
			fine "$name: Node $installed required and available in the project"
		elif [[ -z "$installed" ]]; then
			warn "$name requires Node $required; cannot verify the version in the project"
			[[ -n "$mise" ]] && next_step 20 "check Node in $name: ${CMD}cd $(tilde "$repo") && mise exec -- node --version${RESET}"
		else
			warn "$name requires Node $required, but the project has Node $installed"
			if [[ -n "$mise" ]]; then
				next_step 20 "check the Node version configured for $name: ${CMD}cd $(tilde "$repo") && mise ls node${RESET}"
			else
				next_step 20 "activate Node $required for $name and check with ${CMD}cd $(tilde "$repo") && node --version${RESET}"
			fi
		fi
	done
	rm -rf -- "$versions"
}

ssh_hosts_of_repos() {
	local url
	while read -r _ url; do
		[[ "$url" =~ ^([^@/]+@[^:/]+): ]] && echo "${BASH_REMATCH[1]}"
	done < <(selected_repo_entries) | sort -u
}

SSH_PROBE_DIR=""

# The answer of a server to "ssh -T", one file per host. Every host is asked once
# per run, and all of them at the same time: prefetch_ssh starts the probes in the
# background, ssh_probe waits for the one it needs.
prefetch_ssh() {
	local host
	[[ -n "$SSH_PROBE_DIR" ]] || SSH_PROBE_DIR="$(mktemp -d)"
	for host in "$@"; do
		[[ -n "$host" && ! -e "$SSH_PROBE_DIR/$host.pid" ]] || continue
		(
			timeout "$SSH_CHECK_TIMEOUT_SECONDS" ssh -T -o BatchMode=yes -o ConnectTimeout=10 "$host" >"$SSH_PROBE_DIR/$host.out" 2>&1 </dev/null
			echo $? >"$SSH_PROBE_DIR/$host.done"
		) &
		echo $! >"$SSH_PROBE_DIR/$host.pid"
	done
}

ssh_probe() {
	local host="$1"
	prefetch_ssh "$host"
	while [[ ! -e "$SSH_PROBE_DIR/$host.done" ]]; do
		sleep 0.05
	done
	cat "$SSH_PROBE_DIR/$host.out"
}

# ssh exits with 255 when it cannot connect or authenticate, timeout with 124.
# Any other code means the server accepted the key: GitHub exits with 1, other
# servers with 0 or with the code of their git shell, each with its own message.
ssh_probe_accepted() {
	local host="$1" code
	ssh_probe "$host" >/dev/null
	code="$(cat "$SSH_PROBE_DIR/$host.done" 2>/dev/null)"
	[[ -n "$code" && "$code" != 255 && "$code" != 124 ]]
}

check_ssh() {
	local host output
	while read -r host; do
		[[ -n "$host" ]] || continue
		activity "$BLOCK_TITLE › ssh -T ${host#*@}"
		output="$(ssh_probe "$host")"
		if ssh_probe_accepted "$host"; then
			fine "ssh ${host#*@} authenticated"
		else
			output="${output##*$'\n'}"
			keep_off_log "$output"
			problem "ssh ${REF}${host#*@}${RESET} not authenticated ${DIM}(${output:-no response})${RESET}: clone and fetch of its repos skipped"
			ssh_agent_has_keys || next_step 15 "load the key into the SSH agent: open a terminal (keychain asks for the passphrase), then run again"
		fi
	done < <(ssh_hosts_of_repos)
}

ssh_host_of_url() {
	[[ "$1" =~ ^([^@/]+@[^:/]+): ]] && echo "${BASH_REMATCH[1]}"
}

# Whether git can reach the server of a URL: always for local and HTTPS remotes,
# for SSH remotes only when the server answered the probe.
ssh_url_authenticated() {
	local host
	host="$(ssh_host_of_url "$1")"
	[[ -z "$host" ]] || ssh_probe_accepted "$host"
}

ssh_agent_has_keys() {
	[[ -n "${SSH_AUTH_SOCK:-}" ]] && ssh-add -l >/dev/null 2>&1
}

# A shell started by Claude Code or by a hook has no SSH agent: the agent of
# keychain (or of the desktop keyring) is used when it is running.
load_ssh_agent() {
	ssh_agent_has_keys && return 0
	local keychain keyring
	keychain="$HOME/.keychain/$(hostname)-sh"
	keyring="/run/user/$(id -u)/gcr/ssh"
	if [[ -f "$keychain" ]]; then
		# shellcheck disable=SC1090 # written by keychain on this computer
		source "$keychain" >/dev/null
		ssh_agent_has_keys && return 0
	fi
	if [[ -S "$keyring" ]]; then
		export SSH_AUTH_SOCK="$keyring"
		ssh_agent_has_keys && return 0
	fi
	return 0
}

check_hosts() {
	local hosts_file hostname
	hosts_file="$(hosts_files_to_check)"
	while read -r hostname; do
		if [[ -r "$hosts_file" ]] && grep -qE "^[^#]*[[:space:]]$hostname([[:space:]]|$)" "$hosts_file"; then
			fine "$hostname in the hosts file"
		else
			problem "$hostname is not in the hosts file ${DIM}($hosts_file)${RESET}: add ${REF}127.0.0.1 $hostname${RESET} as administrator"
		fi
	done < <(read_list_entries "$WORKSPACE_NOTES_DIR/hosts.txt")
}

check_environment() {
	section "environment"
	check_commands
	check_node_version
	if $NETWORK_CHECKS; then check_ssh; fi
	check_hosts
}
