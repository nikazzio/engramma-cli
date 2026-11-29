# shellcheck shell=bash

# Git resolves configured URL rewrites without a connection. Local paths can
# also identify the same repository through symlinks or a file:// URL.
local_remote_path() {
	local url="$1" base="$2" candidate git_dir
	case "$url" in
		file:///*) url="${url#file://}"; [[ "$url" != *%* ]] || return 1 ;;
		*:*) return 1 ;;
	esac
	[[ "$url" == /* ]] || url="$base/$url"
	# Use the same directory suffixes and precedence as Git's local clone.
	for candidate in "$url/.git" "$url" "$url.git/.git" "$url.git"; do
		if git_dir="$(git rev-parse --resolve-git-dir "$candidate" 2>/dev/null)"; then
			realpath -e -- "$git_dir"
			return
		fi
	done
	realpath -e -- "$url"
}

validate_checkout() {
	local repo="$1" expected="$2" top origin resolved local_origin local_expected
	if [[ ! -e "$repo/.git" && ! -L "$repo/.git" ]]; then
		if [[ -L "$repo" ]]; then problem "$(path "$repo"): destinazione del clone collegata altrove"; fi
		return 0
	fi
	if ! top="$(git -C "$repo" rev-parse --show-toplevel 2>/dev/null)" ||
		[[ "$top" != "$(realpath -e -- "$repo")" ]]; then
		problem "$(path "$repo"): la destinazione non è la radice di un checkout Git"
		return
	fi
	if ! origin="$(git -C "$repo" remote get-url origin 2>/dev/null)"; then
		problem "$(path "$repo"): origin mancante, atteso $expected"
		return
	fi
	if [[ "$expected" != *:* && "$expected" != /* ]] &&
		git -C "$repo" config --get "remote.$expected.url" >/dev/null 2>&1; then
		# A bare manifest value denotes a relative clone path, even if a
		# remote in this checkout happens to have the same name.
		resolved="$expected"
	else
		resolved="$(git -C "$repo" ls-remote --get-url -- "$expected" 2>/dev/null)" || resolved=""
	fi
	if [[ "$origin" == "$resolved" && ( "$origin" == *:* || "$origin" == /* ) ]]; then return 0; fi
	if local_origin="$(local_remote_path "$origin" "$repo" 2>/dev/null)" &&
		local_expected="$(local_remote_path "$resolved" "$PWD" 2>/dev/null)" &&
		[[ "$local_origin" == "$local_expected" ]]; then return 0; fi
	problem "$(path "$repo"): origin diverso, trovato $origin, atteso $expected"
}

destination_owner_selected() {
	local owner="$1" workspace="${1%%/*}"
	[[ -n "${selected[$workspace]:-}" && ( -z "$REQUESTED_REPO" || "$owner" == "$workspace/$REQUESTED_REPO" ) ]]
}

# A link owns its destination and everything below it. Workspace roots are
# containers. Repo roots are containers too, but a checkout has one owner.
claim_destination() {
	local owner="$1" destination="$2" kind="$3" canonical previous
	if [[ "$kind" == link ]]; then
		canonical="$(realpath -m -- "${destination%/*}")/${destination##*/}"
	else
		canonical="$(realpath -m -- "$destination")"
	fi
	if [[ "$canonical" == "$ENGRAMMA_DIR" || "$canonical" == "$ENGRAMMA_DIR/"* ]]; then
		if destination_owner_selected "$owner"; then problem "$owner: destinazione nell’archivio $(path "$canonical")"; fi
		return
	fi
	[[ "$kind" == directory ]] || {
		previous="${owners[$canonical]:-}"
		if [[ -n "$previous" && "$previous" != "$owner" ]]; then
			destination_conflict "$canonical" "$previous" "$owner"
		fi
		if [[ -z "$previous" ]] || destination_owner_selected "$owner"; then owners[$canonical]="$owner"; fi
	}
	if [[ "$kind" == link ]]; then
		link_owners[$canonical]="$owner"
	else
		# Keep all container owners so shared workspace roots remain valid.
		containers+=("$owner"$'\x1f'"$canonical")
	fi
}

destination_conflict() {
	local destination="$1" first="$2" second="$3"
	if destination_owner_selected "$first" || destination_owner_selected "$second"; then
		problem "destinazione contesa $(path "$destination") tra $first e $second"
	fi
}

claim_repo_context() {
	local folder="$1" repo="$2" owner="$WORKSPACE_NAME/$1" source file
	local note="$WORKSPACE_NOTES_DIR/repo-notes/$folder.md"
	if agent_enabled claude && [[ -f "$note" ]]; then
		claim_destination "$owner" "$repo/$REPO_NOTE_FILE" link
	fi
	if agent_enabled copilot || { $EXPLICIT_AGENTS && agent_enabled codex; }; then
		if [[ -f "$WORKSPACE_NOTES_DIR/AGENTS.md" ]]; then
			claim_destination "$owner" "$repo/$SHARED_WORKSPACE_RULES_FILE" link
		fi
		if [[ -f "$note" ]]; then
			claim_destination "$owner" "$repo/$SHARED_REPO_NOTE_FILE" link
		fi
	fi
	for source in "$WORKSPACE_NOTES_DIR/repo-files/$folder"/* "$WORKSPACE_NOTES_DIR/repo-files/$folder"/.[!.]*; do
		[[ -e "$source" ]] || continue
		file="${source##*/}"
		repo_agent_file_enabled "$file" || continue
		claim_destination "$owner" "$repo/$file" link
	done
	if ! $EXPLICIT_AGENTS || [[ "$ACTIVE_AGENTS" != none ]]; then
		for source in "$WORKSPACE_NOTES_DIR/skills/$folder"/*; do
			[[ -d "$source" && ! -L "$source" && -f "$source/SKILL.md" ]] || continue
			claim_destination "$owner" "$repo/.agents/skills/${source##*/}" link
		done
	fi
}

validate_workspace_destinations() {
	local active="$1" manifest="$WORKSPACE_NOTES_DIR/repos.txt" entry folder url branch extra repo memory_setting
	local location_file="$WORKSPACE_NOTES_DIR/location.txt"
	local memory_file="$WORKSPACE_NOTES_DIR/workspace-memory.txt"
	local -A folders=()
	local selected_repo_found=false
	local -a locations=()
	if [[ -L "$WORKSPACE_NOTES_DIR" || -L "$manifest" ||
		( -e "$manifest" && ( ! -f "$manifest" || ! -r "$manifest" ) ) ]]; then
		if $active; then problem "$WORKSPACE_NAME: lista dei repo non valida in $(path "$manifest")"; fi
		return
	fi
	if [[ -L "$location_file" || ( -e "$location_file" && ( ! -f "$location_file" || ! -r "$location_file" ) ) ]]; then
		if $active; then problem "$WORKSPACE_NAME: posizione non valida in $(path "$location_file")"; fi
		return
	fi
	mapfile -t locations < <(read_list_entries "$location_file")
	if [[ "${#locations[@]}" -gt 1 || "${locations[0]:-}" =~ (^|/)(\.\.?)(/|$)|^/|[[:space:][:cntrl:]] ]]; then
		if $active; then problem "$WORKSPACE_NAME: posizione non valida in $(path "$location_file")"; fi
		return
	fi
	if [[ -L "$memory_file" || ( -e "$memory_file" && ( ! -f "$memory_file" || ! -r "$memory_file" ) ) ]]; then
		if $active; then problem "$WORKSPACE_NAME: scelta della memoria non valida in $(path "$memory_file")"; fi
		return
	fi
	memory_setting="$(workspace_memory_setting)"
	if [[ ! "$memory_setting" =~ ^(on|off)$ ]]; then
		if $active; then problem "$WORKSPACE_NAME: in $(path "$memory_file") usa on oppure off"; fi
		return
	fi
	if [[ "$WORKSPACE_DIR" != /* || "$WORKSPACE_DIR" =~ [[:cntrl:]] ]]; then
		if $active; then problem "$WORKSPACE_NAME: cartella non valida $(path "$WORKSPACE_DIR")"; fi
		return
	fi

	claim_destination "$WORKSPACE_NAME" "$WORKSPACE_DIR" directory
	for entry in .claude docs AGENTS.md mise.toml; do
		repo_agent_file_enabled "$entry" || continue
		[[ -e "$WORKSPACE_NOTES_DIR/$entry" ]] || continue
		claim_destination "$WORKSPACE_NAME" "$WORKSPACE_DIR/$entry" link
	done
	if [[ "$CLAUDE_MEMORY" == on && "$memory_setting" == on ]]; then
		claim_destination "$WORKSPACE_NAME" "$(claude_memory_dir_for "$WORKSPACE_DIR")" link
	fi

	while read -r folder url branch extra; do
		if [[ "$folder" == -* || "$folder" == */* || "$folder" =~ [[:cntrl:]] ||
			"$folder" == . || "$folder" == .. || "$folder" == .git || "$folder" == _workspace || -z "$url" || "$url" == -* || -n "$extra" || "$url" =~ [[:cntrl:]] ]] ||
			{ [[ -n "$branch" ]] && { [[ "$branch" == -* ]] || ! git check-ref-format "refs/heads/$branch"; }; }; then
			if $active; then problem "$WORKSPACE_NAME: voce non valida in $(path "$manifest"): $folder"; fi
			continue
		fi
		if [[ -v 'folders[$folder]' ]]; then
			if $active; then problem "$WORKSPACE_NAME: cartella di repo ripetuta in $(path "$manifest"): $folder"; fi
			continue
		fi
		folders[$folder]=1
		if is_reserved_repo_folder "$folder"; then
			if $active; then reserved_repo_folder_problem "$folder" "$url"; fi
			continue
		fi
		repo="$WORKSPACE_DIR/$folder"
		claim_destination "$WORKSPACE_NAME/$folder" "$repo" repo
		claim_repo_context "$folder" "$repo"
		if [[ "$CLAUDE_MEMORY" == on ]]; then
			claim_destination "$WORKSPACE_NAME/$folder" "$(claude_memory_dir_for "$repo")" link
		fi
		if $active && repo_selected "$folder"; then
			selected_repo_found=true
			validate_checkout "$repo" "$url"
		fi
	done < <(repo_entries)
	if $active && [[ -n "$REQUESTED_REPO" ]] && ! $selected_repo_found; then
		problem "$WORKSPACE_NAME: repo '$REQUESTED_REPO' assente o non valido in $(path "$manifest")"
	fi
}

validate_project_destinations() {
	local name requested_path="$REQUESTED_PATH" requested_workspace="${1:-}"
	local active record destination owner ancestor
	local -A selected=() owners=() link_owners=()
	local -a containers=()
	for name in "$@"; do selected[$name]=1; done
	for name in $(available_workspaces); do
		is_workspace "$name" || continue
		active=false
		[[ ! -v 'selected[$name]' ]] || active=true
		REQUESTED_PATH=""
		[[ "$name" != "$requested_workspace" ]] || REQUESTED_PATH="$requested_path"
		load_workspace "$name"
		validate_workspace_destinations "$active"
	done
	REQUESTED_PATH="$requested_path"

	for destination in "${!link_owners[@]}"; do
		containers+=("${link_owners[$destination]}"$'\x1f'"$destination")
	done
	for record in "${containers[@]}"; do
		owner="${record%%$'\x1f'*}"
		destination="${record#*$'\x1f'}"
		ancestor="$destination"
		while [[ -n "$ancestor" ]]; do
			if [[ -v 'link_owners[$ancestor]' && "${link_owners[$ancestor]}" != "$owner" ]]; then
				destination_conflict "$ancestor" "${link_owners[$ancestor]}" "$owner"
			fi
			ancestor="${ancestor%/*}"
		done
	done
}
