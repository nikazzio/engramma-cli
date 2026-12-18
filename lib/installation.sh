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

# The caller captures the fingerprint before reading or validating the file.
# Recheck it under the operation's lock before publishing the completed copy.
publish_staged_file() {
	local staging="$1" file="$2" before="$3" current
	if [[ "$before" == absent ]]; then
		mv -Tn -- "$staging" "$file" && [[ ! -e "$staging" ]]
		return
	fi
	[[ "$before" == file:* && -w "$file" ]] || return 1
	chmod -- "${before##*:}" "$staging" || return 1
	[[ "$(installation_fingerprint "$file")" == "$before" ]] || return 1
	# An editor can save between the check and the replacement: the original is
	# first renamed aside (an open editor keeps its inode), verified there, and the
	# new copy is linked in only where no file has appeared meanwhile, as
	# lib/resolve.py does. A version saved in between is kept, never overwritten.
	local aside displaced
	aside="$(mktemp -d -- "${file%/*}/.engramma-displaced-XXXXXXXX")" || return 1
	displaced="$aside/original"
	mv -T -- "$file" "$displaced" || { rmdir -- "$aside"; return 1; }
	if [[ "$(installation_fingerprint "$displaced")" != "$before" ]]; then
		if mv -Tn -- "$displaced" "$file" && [[ ! -e "$displaced" ]]; then
			rmdir -- "$aside"
		else
			printf 'the previous version of %s is kept in %s\n' "$file" "$displaced" >&2
		fi
		return 1
	fi
	if ! ln -- "$staging" "$file" 2>/dev/null; then
		# A file appeared at the destination: it stays, the original is kept aside.
		[[ -e "$file" ]] && printf 'the previous version of %s is kept in %s\n' "$file" "$displaced" >&2
		[[ -e "$file" ]] || { mv -Tn -- "$displaced" "$file" && rmdir -- "$aside"; }
		return 1
	fi
	rm -f -- "$staging" "$displaced"
	rmdir -- "$aside"
}

# Never publish partial output from a failed writer.
write_file_atomically() (
	local file="$1" before="$2" staging
	shift 2
	mkdir -p -- "${file%/*}" || return 1
	staging="$(mktemp -- "$file.engramma-XXXXXXXX")" || return 1
	trap 'rm -f -- "$staging"' EXIT
	"$@" >"$staging" && publish_staged_file "$staging" "$file" "$before"
)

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
		warn "cannot record $(path "$1") for the uninstall"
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
		problem "previous copy of $(path "$file") kept in $(path "$staged")"
	fi
	[[ "$current" == "$expected" ]] && return 1
	return 2
}

remove_recorded_installation() {
	local directory receipt file expected current key removal
	directory="$(installation_directory)" || { problem "installation record not accessible"; return; }
	# An unreadable registry would look empty and leave installed files behind.
	if [[ -e "$directory" || -L "$directory" ]] &&
		! [[ -d "$directory" && ! -L "$directory" && -r "$directory" && -x "$directory" ]]; then
		problem "installation record unreadable in $(path "$directory")"
		return
	fi
	for receipt in "$directory"/*; do
		[[ -f "$receipt" && ! -L "$receipt" ]] || continue
		if ! { IFS= read -r -d '' file && IFS= read -r -d '' expected; } <"$receipt" ||
			! key="$(installation_key "$file")" || [[ "${receipt##*/}" != "$key" ]] ||
			[[ "$file" != "$(installation_path "$file")" ||
				! "$expected" =~ ^(link:[0-9a-f]{64}|file:[0-9a-f]{64}:[0-7]{1,4})$ ]]; then
			problem "invalid installation record entry in $(path "$receipt")"
			continue
		fi
		if ! current="$(installation_fingerprint "$file")"; then
			problem "cannot verify $(path "$file")"
			continue
		fi
		if [[ "$current" == link:* ]]; then UNINSTALL_LINKS[$file]=1; fi
		if [[ "$current" == "$expected" && "$current" != absent ]] && outside_project_checkout "$file"; then
			if [[ "$MODE" == dry ]]; then
				would "would remove $(path "$file")"
			else
				removal=0
				remove_unchanged_file "$file" "$expected" || removal=$?
				case "$removal" in
				0)
					ok "removed $(path "$file")"
					current=absent
					;;
				2) warn "kept $(path "$file"): changed during the uninstall" ;;
				*)
					problem "cannot remove $(path "$file")"
					continue
					;;
				esac
			fi
		elif [[ "$current" != absent ]]; then
			warn "kept $(path "$file"): file changed or part of a checkout"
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
		rm -f -- "$receipt" || problem "cannot update the record in $(path "$receipt")"
	done
	for state in "${UNINSTALL_MERGE_STATES[@]}"; do
		[[ -d "$state" && ! -L "$state" ]] || continue
		rm -rf -- "$state" || problem "cannot remove the merge state in $(path "$state")"
	done
}

skip_uninstall_link() {
	local file
	[[ "$COMMAND" == uninstall ]] || return 1
	file="$(installation_path "$1")" || return 1
	[[ -n "${UNINSTALL_LINKS[$file]:-}" ]]
}
