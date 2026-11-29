# shellcheck shell=bash

declare -A UNINSTALL_LINKS=()

installation_directory() {
	local profile
	profile="$(agent_profile_path "$ENGRAMMA_DIR")" || return 1
	printf '%s/installation/%s\n' "$ENGRAMMA_STATE_DIR" "${profile##*/}"
}

installation_path() {
	local file="$1" parent
	[[ "$file" == /* && -n "${file##*/}" ]] || return 1
	parent="$(realpath -m -- "${file%/*}/")" || return 1
	printf '%s/%s\n' "${parent%/}" "${file##*/}"
}

installation_key() {
	local digest
	digest="$(printf '%s' "$1" | sha256sum)" || return 1
	printf '%s\n' "${digest%% *}"
}

installation_fingerprint() {
	local file="$1" digest permissions
	if [[ -L "$file" ]]; then
		digest="$(readlink -z -- "$file" | sha256sum)" || return 1
		printf 'link:%s\n' "${digest%% *}"
	elif [[ -f "$file" ]]; then
		digest="$(sha256sum <"$file")" && permissions="$(stat -c %a -- "$file")" || return 1
		printf 'file:%s:%s\n' "${digest%% *}" "$permissions"
	elif [[ ! -e "$file" ]]; then
		printf '%s\n' absent
	fi
}

outside_project_checkout() {
	local file="$1"
	[[ "$file" != "$ENGRAMMA_DIR/"* && "$file" != "$PROGRAM_DIR/"* ]] &&
		[[ "$(git -C "${file%/*}" rev-parse --is-inside-work-tree 2>/dev/null)" != true ]]
}

# Adopt ownership only for a new file. Refresh it only when the previous
# version still matched the receipt before Engramma wrote to it.
save_installation_receipt() (
	local file before="$2" after directory receipt staging key
	[[ -n "$before" ]] || return 0
	file="$(installation_path "$1")" || return 0
	after="$(installation_fingerprint "$file")" || return 1
	[[ -n "$after" && "$after" != absent && "$after" != "$before" ]] || return 0
	directory="$(installation_directory)" && key="$(installation_key "$file")" || return 1
	receipt="$directory/$key"
	if [[ "$before" != absent ]]; then
		cmp -s -- "$receipt" <(printf '%s\0%s\0' "$file" "$before") || return 0
	fi
	# Configured global destinations can point into a project. Never remove
	# a file from a checkout as part of uninstalling the workstation.
	outside_project_checkout "$file" || return 0
	umask 077
	mkdir -p -- "$directory" || return 1
	staging="$(mktemp -- "$directory/.receipt-XXXXXXXX")" || return 1
	trap 'rm -f -- "$staging"' EXIT
	printf '%s\0%s\0' "$file" "$after" >"$staging" && mv -T -- "$staging" "$receipt"
)

track_installed_file() {
	if ! save_installation_receipt "$@"; then
		warn "impossibile registrare $(path "$1") per la disinstallazione"
	fi
}

remove_recorded_installation() {
	local directory receipt file expected current key
	directory="$(installation_directory)" || { problem "registro di installazione inaccessibile"; return; }
	for receipt in "$directory"/*; do
		[[ -f "$receipt" && ! -L "$receipt" ]] || continue
		if ! { IFS= read -r -d '' file && IFS= read -r -d '' expected; } <"$receipt" ||
			! key="$(installation_key "$file")" || [[ "${receipt##*/}" != "$key" ]] ||
			[[ "$file" != "$(installation_path "$file")" ||
				! "$expected" =~ ^(link:[0-9a-f]{64}|file:[0-9a-f]{64}:[0-7]{1,4})$ ]]; then
			problem "voce del registro di installazione non valida in $(path "$receipt")"
			continue
		fi
		if ! current="$(installation_fingerprint "$file")"; then
			problem "impossibile verificare $(path "$file")"
			continue
		fi
		if [[ "$current" == link:* ]]; then UNINSTALL_LINKS[$file]=1; fi
		if [[ "$current" == "$expected" && "$current" != absent ]] && outside_project_checkout "$file"; then
			if [[ "$MODE" == dry ]]; then
				would "rimuoverei $(path "$file")"
			elif rm -- "$file"; then
				ok "rimosso $(path "$file")"
			else
				problem "impossibile rimuovere $(path "$file")"
				continue
			fi
		elif [[ "$current" != absent ]]; then
			warn "conservato $(path "$file"): file modificato o appartenente a un checkout"
		fi
		if [[ "$MODE" == run ]] && ! rm -- "$receipt"; then
			problem "impossibile aggiornare il registro per $(path "$file")"
		fi
	done
}

skip_uninstall_link() {
	local file
	[[ "$COMMAND" == uninstall ]] || return 1
	file="$(installation_path "$1")" || return 1
	[[ -n "${UNINSTALL_LINKS[$file]:-}" ]]
}
