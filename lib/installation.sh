# shellcheck shell=bash

declare -A UNINSTALL_LINKS=()
UNINSTALL_RECEIPTS=()
UNINSTALL_MERGE_STATES=()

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

# Move the file aside before the final check. A write that lands meanwhile
# goes either into a new file at the original path or into the moved file,
# which then no longer matches and is put back. Returns 2 when kept.
remove_unchanged_file() {
	local file="$1" expected="$2" staged current
	staged="$(mktemp -u -- "${file%/*}/.${file##*/}.engramma-XXXXXXXX")" &&
		mv -T -- "$file" "$staged" || return 1
	current="$(installation_fingerprint "$staged")"
	if [[ "$current" == "$expected" ]] && rm -- "$staged"; then
		return 0
	fi
	# A hard link never replaces a file written at the original path.
	if ! { ln -PT -- "$staged" "$file" 2>/dev/null && rm -- "$staged"; }; then
		problem "copia precedente di $(path "$file") conservata in $(path "$staged")"
	fi
	[[ "$current" == "$expected" ]] && return 1
	return 2
}

remove_recorded_installation() {
	local directory receipt file expected current key removal
	directory="$(installation_directory)" || { problem "registro di installazione inaccessibile"; return; }
	# An unreadable registry would look empty and leave installed files behind.
	if [[ -e "$directory" || -L "$directory" ]] &&
		! [[ -d "$directory" && ! -L "$directory" && -r "$directory" && -x "$directory" ]]; then
		problem "registro di installazione illeggibile in $(path "$directory")"
		return
	fi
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
			else
				removal=0
				remove_unchanged_file "$file" "$expected" || removal=$?
				case "$removal" in
				0)
					ok "rimosso $(path "$file")"
					current=absent
					;;
				2) warn "conservato $(path "$file"): modificato durante la disinstallazione" ;;
				*)
					problem "impossibile rimuovere $(path "$file")"
					continue
					;;
				esac
			fi
		elif [[ "$current" != absent ]]; then
			warn "conservato $(path "$file"): file modificato o appartenente a un checkout"
		fi
		UNINSTALL_RECEIPTS+=("$receipt")
		# Merge state is keyed like the receipt. Once the merged file is gone it
		# only ties a future setup to this archive path.
		if [[ "$current" == absent ]]; then UNINSTALL_MERGE_STATES+=("$ENGRAMMA_STATE_DIR/merge/$key"); fi
	done
}

# Receipts also tell a retry which links to keep. Drop them only after
# every other uninstall step has succeeded.
forget_installation_receipts() {
	local receipt state
	for receipt in "${UNINSTALL_RECEIPTS[@]}"; do
		rm -f -- "$receipt" || problem "impossibile aggiornare il registro in $(path "$receipt")"
	done
	for state in "${UNINSTALL_MERGE_STATES[@]}"; do
		[[ -d "$state" && ! -L "$state" ]] || continue
		rm -rf -- "$state" || problem "impossibile rimuovere lo stato del merge in $(path "$state")"
	done
}

skip_uninstall_link() {
	local file
	[[ "$COMMAND" == uninstall ]] || return 1
	file="$(installation_path "$1")" || return 1
	[[ -n "${UNINSTALL_LINKS[$file]:-}" ]]
}
