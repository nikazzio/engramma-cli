# shellcheck shell=bash
# shellcheck disable=SC2153 # FILE, REF, CMD and the other colors come from lib/theme.sh

REPO_NOTE_FILE="CLAUDE.local.md"
SHARED_REPO_NOTE_FILE=".engramma-notes.md"
SHARED_WORKSPACE_RULES_FILE=".engramma-workspace.md"
WORKTREE_INCLUDE_FILE=".worktreeinclude"
# A leading # or !, a wildcard, a backslash or a trailing space in a file name.
GIT_PATTERN_SYNTAX='^[#!]|[][*?\\]| $'
WORKTREE_INCLUDE_HEADER="# Engramma: personal files copied into new worktrees. eng sync rewrites this file. sha256"

# With "adopt" a real folder in place of the link is merged into engramma even
# when it has files engramma lacks: only for folders that belong to engramma,
# like the memory Claude Code writes before the link exists.
ensure_link() {
	local target="$1" link="$2" label="$3" adopt="${4:-}" copied_var="${5:-}" pending

	for pending in "$link".engramma-*/original; do
		[[ -d "$pending" ]] || continue
		problem "${REF}$label${RESET}: adoption interrupted; original directory kept in $(path "$pending")"
		return
	done

	if [[ -L "$link" ]]; then
		if [[ "$(readlink "$link")" == "$target" ]]; then
			fine "${REF}$label${RESET} $ICON_ARROW symlink ok"
		else
			problem "${REF}$label${RESET}: symlink to $(path "$(readlink "$link")"), not to engramma: leaving it alone"
		fi
		return
	fi

	if [[ -d "$link" && -e "$link/.git" ]]; then
		report_repo_in_place_of_link "$link" "$label"
		return
	fi

	if [[ -d "$link" && "$target" == "$ENGRAMMA_DIR"/* && ! -f "$target" ]]; then
		adopt_directory "$target" "$link" "$label" "$adopt" "$copied_var"
		return
	fi

	if [[ -f "$link" && -f "$target" ]] && cmp -s "$link" "$target"; then
		case "$MODE" in
			dry) would "${REF}$label${RESET}: identical copy of engramma's file $ICON_ARROW would replace it with the symlink" ;;
			check) problem "${REF}$label${RESET}: identical copy of engramma's file in place of the symlink ${DIM}(eng sync replaces it)${RESET}" ;;
			*)
				if replace_global_link "$target" "$link"; then
					ok "${REF}$label${RESET}: identical copy replaced by the symlink"
				else
					problem "$label: cannot replace the identical copy in $(path "$link")"
				fi
				;;
		esac
		return
	fi

	if [[ -e "$link" ]]; then
		review_conflict "$target" "$link" && return
		problem "${REF}$label${RESET}: local file differs from engramma's, not overwriting it ${DIM}($(path "$link"))${RESET}"
		fix_with 45 "${CMD}diff $(tilde "$link") $(tilde "$target")${RESET}: move what you need into engramma, then ${CMD}rm $(tilde "$link")${RESET} and run again"
		return
	fi

	case "$MODE" in
		dry) would "${REF}$label${RESET} $ICON_ARROW symlink to $(path "$target")" ;;
		check) problem "${REF}$label${RESET}: symlink missing" ;;
		*)
			if { [[ -e "$target" ]] || mkdir -p -- "$target"; } &&
				mkdir -p -- "${link%/*}" && ln -sT -- "$target" "$link"; then
				ok "${REF}$label${RESET} $ICON_ARROW symlink created ${DIM}($(path "$target"))${RESET}"
			else
				problem "$label: cannot create the link $(path "$link")"
			fi
			;;
	esac
}

# A git clone where engramma wants a link (a repo cloned by hand in the workspace
# folder, with the name of its notes): never touched, with the way out.
report_repo_in_place_of_link() {
	local link="$1" label="$2" origin folder
	origin="$(git -C "$link" remote get-url origin 2>/dev/null)"
	problem "${REF}$label${RESET} is a git clone${origin:+ of $origin}, not engramma's notes: leaving it alone"
	[[ -n "$origin" ]] || return 0
	folder="$(suggested_repo_folder "$origin")"
	next_step 44 "${CMD}mv $(tilde "$link") $(tilde "$(dirname "$link")")/$folder${RESET}, then in $(path "$WORKSPACE_NOTES_DIR/repos.txt") add ${CMD}$folder $origin${RESET}"
}

# A real folder where engramma wants a link (a memory written before the link
# existed, a copy left by detach): the files engramma lacks are moved into it,
# the identical ones dropped, then the folder becomes a link. Files that differ
# from engramma stop everything, so nothing is ever overwritten; a backup of the
# whole folder stays in $BACKUP_DIR, outside the archive.
adopt_directory() {
	local target="$1" link="$2" label="$3" adopt="$4" copied_var="${5:-}" relative new=() different=()
	if [[ -n "$(find "$link" -mindepth 1 ! -type f ! -type d -print -quit)" ]]; then
		problem "${REF}$label${RESET}: the directory contains links or special items; leaving it untouched"
		return
	fi
	while IFS= read -r -d '' relative; do
		relative="${relative#./}"
		if [[ ! -e "$target/$relative" ]]; then
			new+=("$relative")
		elif ! cmp -s "$link/$relative" "$target/$relative"; then
			review_conflict "$target/$relative" "$link/$relative" || different+=("$relative")
		fi
	done < <(cd "$link" && find . -type f -print0 | LC_ALL=C sort -z)

	if ((${#new[@]})) && [[ "$adopt" != adopt ]]; then
		problem "${REF}$label${RESET}: local directory with ${#new[@]} files engramma does not have, leaving it alone ${DIM}($(path "$link"))${RESET}"
		fix_with 45 "$(path "$link"): if it is yours, move it into engramma and run again; if it belongs to something else, remove $label from engramma"
		return
	fi

	if ((${#different[@]})); then
		problem "${REF}$label${RESET}: local directory with files that differ from engramma's: ${REF}${different[*]:0:5}${RESET} ${DIM}($(path "$link"))${RESET}"
		fix_with 45 "${CMD}diff -r $(tilde "$link") $(tilde "$target")${RESET}: move what you need into engramma, then ${CMD}rm -r $(tilde "$link")${RESET} and run again"
		return
	fi

	case "$MODE" in
		dry) would "${REF}$label${RESET}: would merge the local directory into engramma (${#new[@]} new files), then symlink" ;;
		check) problem "${REF}$label${RESET}: local directory in place of the symlink ${DIM}(eng sync merges it into engramma: ${#new[@]} new files)${RESET}" ;;
		*)
			local backup staging
			backup="$BACKUP_DIR/adopted/$BACKUP_STAMP/$(claude_project_key "$link")"
			if [[ -e "$backup" ]] || ! mkdir -p "$(dirname "$backup")" "$target" ||
				! cp -a "$link" "$backup" || ! diff -qr "$link" "$backup" >/dev/null; then
				problem "${REF}$label${RESET}: backup failed or differs from the original; local directory untouched"
				return
			fi
			while IFS= read -r -d '' relative; do
				relative="${relative#./}"
				if ! mkdir -p -- "$target/$relative"; then
					problem "${REF}$label${RESET}: cannot copy a directory; local directory untouched, backup in $(path "$backup")"
					return
				fi
			done < <(cd "$backup" && find . -mindepth 1 -type d -print0)
			for relative in "${new[@]}"; do
				if ! mkdir -p "$(dirname "$target/$relative")" ||
					! cp -a -n -T -- "$link/$relative" "$target/$relative" ||
					! cmp -s -- "$link/$relative" "$target/$relative"; then
					problem "${REF}$label${RESET}: copy failed or differs from the original; local directory untouched, backup in $(path "$backup")"
					return
				fi
				if [[ -n "$copied_var" ]]; then
					local -n copied="$copied_var"
					copied+=("$relative")
				fi
			done
			if ! diff -qr "$link" "$backup" >/dev/null; then
				problem "${REF}$label${RESET}: the local directory changed during the copy; leaving it untouched"
				return
			fi
			while IFS= read -r -d '' relative; do
				relative="${relative#./}"
				if ! cmp -s -- "$backup/$relative" "$target/$relative"; then
					problem "${REF}$label${RESET}: file check failed; local directory untouched, backup in $(path "$backup")"
					return
				fi
			done < <(cd "$backup" && find . -type f -print0)
			staging="$(mktemp -d "${link}.engramma-XXXXXXXX")" || {
				problem "${REF}$label${RESET}: cannot prepare the link; local directory untouched"
				return
			}
			if ! mv -- "$link" "$staging/original"; then
				rmdir "$staging"
				problem "${REF}$label${RESET}: cannot move the local directory; it stays untouched"
				return
			fi
			if ! ln -sT -- "$target" "$link"; then
				if mv -- "$staging/original" "$link"; then
					rmdir "$staging"
					problem "${REF}$label${RESET}: link not created; local directory restored"
				else
					problem "${REF}$label${RESET}: link not created; original directory in $(path "$staging/original"), backup in $(path "$backup")"
				fi
				return
			fi
			rm -rf "$staging"
			ok "${REF}$label${RESET}: ${#new[@]} new files merged into engramma, now a symlink ${DIM}(backup in $(path "$backup"))${RESET}"
			;;
	esac
}

append_exclusion() (
	local file="$1" pattern="$2" staging
	[[ ! -L "$file" ]] || return 1
	mkdir -p -- "${file%/*}" || return 1
	staging="$(mktemp -- "$file.engramma-XXXXXXXX")" || return 1
	trap 'rm -f -- "$staging"' EXIT
	if [[ -e "$file" ]]; then
		cp -p -- "$file" "$staging" || return 1
		if [[ -s "$staging" && -n "$(tail -c 1 -- "$staging")" ]]; then
			printf '\n' >>"$staging" || return 1
		fi
	fi
	printf '%s\n' "$pattern" >>"$staging" && mv -T -- "$staging" "$file"
)

ensure_excluded() {
	local repo="$1" pattern="$2" exclude_file
	if ! exclude_file="$(git -C "$repo" rev-parse --path-format=absolute --git-path info/exclude)" ||
		[[ "$exclude_file" != /* ]]; then
		problem "$pattern: cannot find the Git exclusions"
		return 1
	fi

	if [[ -f "$exclude_file" ]] && grep -qxF -- "$pattern" "$exclude_file"; then
		return 0
	fi

	case "$MODE" in
		dry) would "${FILE}$pattern${RESET} $ICON_ARROW .git/info/exclude" ;;
		check) problem "${FILE}$pattern${RESET} is not in .git/info/exclude" ;;
		*)
			if append_exclusion "$exclude_file" "$pattern"; then
				ok "${FILE}$pattern${RESET} $ICON_ARROW .git/info/exclude"
			else
				problem "$pattern: cannot update the Git exclusions"
				return 1
			fi
			;;
	esac
	return 0
}

write_repo_note() (
	local file="$1" content="$2" staging
	staging="$(mktemp -- "$file.engramma-XXXXXXXX")" || return 1
	trap 'rm -f -- "$staging"' EXIT
	printf '%s\n' "$content" >"$staging" || return 1
	if [[ -e "$file" ]]; then
		chmod --reference="$file" "$staging" && mv -T -- "$staging" "$file"
	else
		mv -Tn -- "$staging" "$file" && [[ ! -e "$staging" ]]
	fi
)

# Include HEAD so staging a deletion cannot turn a team path into a personal
# one. A failed lookup never grants permission to replace a file.
repo_path_untracked() {
	local tracked tree=(--with-tree=HEAD)
	# Before the first commit there is no HEAD to compare: the index alone is
	# checked, only when HEAD is a branch that does not exist yet.
	if ! git -C "$1" rev-parse --verify --quiet HEAD >/dev/null 2>&1 &&
		git -C "$1" symbolic-ref --quiet HEAD >/dev/null 2>&1 &&
		! git -C "$1" show-ref --verify --quiet "$(git -C "$1" symbolic-ref --quiet HEAD)"; then
		tree=()
	fi
	if ! tracked="$(git -C "$1" ls-files "${tree[@]}" -- ":(literal)$2" 2>/dev/null)"; then
		problem "$2: cannot verify the Git index and current commit, leaving the path untouched"
		return 2
	fi
	[[ -z "$tracked" ]]
}

# Claude Code counts CLAUDE.local.md as a CLAUDE.md and then stops reading
# AGENTS.md by default. Where the team keeps AGENTS.md without a CLAUDE.md, the
# note file imports it before the personal note.
repo_note_imports_agents() {
	[[ -f "$1/AGENTS.md" && ! -e "$1/CLAUDE.md" ]]
}

# True when $1 is a note file written by engramma for the note $2, with or
# without the AGENTS.md import.
is_repo_note_import() {
	[[ "$1" == "@$2" || "$1" == "@AGENTS.md"$'\n'"@$2" ]]
}

ensure_repo_note() {
	local repo="$1" name="$2"
	local note="$WORKSPACE_NOTES_DIR/repo-notes/$name.md"
	local file="$repo/$REPO_NOTE_FILE"
	local expected="@$note" current=""
	if repo_note_imports_agents "$repo"; then expected="@AGENTS.md"$'\n'"$expected"; fi

	[[ -f "$note" ]] || return 0
	if ! repo_path_untracked "$repo" "$REPO_NOTE_FILE"; then
		problem "${FILE}$REPO_NOTE_FILE${RESET}: team file or Git index unreadable, personal note skipped"
		return
	fi
	if [[ -L "$file" || ( -e "$file" && ! -f "$file" ) ]]; then
		problem "${FILE}$REPO_NOTE_FILE${RESET}: invalid note destination"
		return
	fi
	[[ -f "$file" ]] && current="$(cat -- "$file")"
	if [[ -f "$file" && "$current" == "$expected" ]]; then
		fine "${FILE}$REPO_NOTE_FILE${RESET} $ICON_ARROW @import ok"
	elif [[ -f "$file" ]] && ! is_repo_note_import "$current" "$note" && ! cmp -s -- "$file" "$note" \
		&& [[ "$current" != "@AGENTS.md"$'\n\n'"$(cat -- "$note")" ]]; then
		problem "${FILE}$REPO_NOTE_FILE${RESET} has its own content: not overwriting it ${DIM}(move it to repo-notes/$name.md)${RESET}"
		return
	else
		case "$MODE" in
			dry) would "${FILE}$REPO_NOTE_FILE${RESET} $ICON_ARROW @import of the personal note" ;;
			check)
				if is_repo_note_import "$current" "$note"; then
					problem "${FILE}$REPO_NOTE_FILE${RESET}: @import out of date ${DIM}(eng sync updates it)${RESET}"
				elif [[ -f "$file" ]]; then
					problem "${FILE}$REPO_NOTE_FILE${RESET}: copy of the note in place of the @import ${DIM}(eng sync replaces it)${RESET}"
				else
					problem "${FILE}$REPO_NOTE_FILE${RESET} missing: Claude does not load the personal note"
				fi
				;;
			*)
				ensure_excluded "$repo" "$REPO_NOTE_FILE" || return
				if write_repo_note "$file" "$expected"; then
					ok "${FILE}$REPO_NOTE_FILE${RESET} updated $ICON_ARROW @$(path "$note")"
				else
					problem "${FILE}$REPO_NOTE_FILE${RESET}: note write failed"
				fi
				return
				;;
		esac
	fi
	if [[ -e "$file" ]]; then ensure_excluded "$repo" "$REPO_NOTE_FILE"; fi
	return 0
}

project_skills() {
	local repo="$1" name="$2" action="$3" target rel link skill
	if [[ "$action" == link ]] && $EXPLICIT_AGENTS && [[ "$ACTIVE_AGENTS" == none ]]; then return 0; fi
	for target in "$WORKSPACE_NOTES_DIR/skills/$name"/*; do
		[[ -d "$target" && ! -L "$target" && -f "$target/SKILL.md" ]] || continue
		skill="${target##*/}"
		if [[ ! "$skill" =~ ^[a-z0-9][a-z0-9-]*$ ]]; then
			problem "Invalid skill name: $skill"
			continue
		fi
		rel=".agents/skills/$skill"
		link="$repo/$rel"
		if [[ -L "$repo/.agents" || -L "$repo/.agents/skills" ]]; then
			problem "Skill directory linked elsewhere: $rel"
			continue
		fi
		if [[ "$action" == detach ]]; then
			detach_repo_link "$repo" "$rel" "$skill" "$target"
			continue
		fi
		if ! repo_path_untracked "$repo" "$rel" || [[ -e "$link" && ! -L "$link" ]]; then
			problem "Skill already present in the project: $rel"
			continue
		fi
		if [[ -L "$link" && "$(readlink "$link")" != "$target" ]]; then
			problem "Skill linked elsewhere: $rel"
			continue
		fi
		ensure_excluded "$repo" "/$rel" || continue
		ensure_link "$target" "$link" "$skill"
	done
	return 0
}

ensure_repo_files() {
	project_skills "$1" "$2" link
	local repo="$1" name="$2" source
	local files_dir="$WORKSPACE_NOTES_DIR/repo-files/$name"
	[[ -d "$files_dir" ]] || return 0

	local file
	for source in "$files_dir"/* "$files_dir"/.[!.]*; do
		[[ -e "$source" ]] || continue
		file="$(basename "$source")"
		repo_agent_file_enabled "$file" || continue
		# A file the team versions stays theirs: a link would show up as a change.
		if ! repo_path_untracked "$repo" "$file"; then
			problem "${FILE}$file${RESET}: tracked in the repo, not linking it ${DIM}(repo-files/$name/$file)${RESET}"
			continue
		fi
		ensure_excluded "$repo" "/$file" || continue
		ensure_link "$source" "$repo/$file" "$file"
	done
}

# The personal files Engramma links into the repo, under the same conditions as
# the linking code, in WORKTREE_INCLUDE_ENTRIES. A sync lists only files in place.
worktree_include_entries() {
	local repo="$1" name="$2" source entry skill
	local -a candidates=()
	WORKTREE_INCLUDE_ENTRIES=()
	if agent_enabled claude && [[ -f "$WORKSPACE_NOTES_DIR/repo-notes/$name.md" ]]; then
		candidates+=("$REPO_NOTE_FILE")
	fi
	if agent_enabled copilot || { $EXPLICIT_AGENTS && agent_enabled codex; }; then
		[[ -f "$WORKSPACE_NOTES_DIR/repo-notes/$name.md" ]] && candidates+=("$SHARED_REPO_NOTE_FILE")
		[[ -f "$WORKSPACE_NOTES_DIR/AGENTS.md" ]] && candidates+=("$SHARED_WORKSPACE_RULES_FILE")
	fi
	if ! { $EXPLICIT_AGENTS && [[ "$ACTIVE_AGENTS" == none ]]; }; then
		for source in "$WORKSPACE_NOTES_DIR/skills/$name"/*; do
			skill="${source##*/}"
			[[ -d "$source" && ! -L "$source" && -f "$source/SKILL.md" && "$skill" =~ ^[a-z0-9][a-z0-9-]*$ ]] || continue
			candidates+=(".agents/skills/$skill")
		done
	fi
	for source in "$WORKSPACE_NOTES_DIR/repo-files/$name"/* "$WORKSPACE_NOTES_DIR/repo-files/$name"/.[!.]*; do
		[[ -e "$source" ]] || continue
		entry="${source##*/}"
		repo_agent_file_enabled "$entry" && candidates+=("$entry")
	done
	for entry in "${candidates[@]}"; do
		if [[ "$MODE" == run && ! -e "$repo/$entry" && ! -L "$repo/$entry" ]]; then continue; fi
		repo_path_untracked "$repo" "$entry" || continue
		# Git patterns read these characters as syntax: the name would never match.
		if [[ "$entry" =~ $GIT_PATTERN_SYNTAX ]]; then
			warn "${FILE}$entry${RESET}: not listed in $WORKTREE_INCLUDE_FILE, its name holds characters that Git patterns treat as syntax"
			continue
		fi
		WORKTREE_INCLUDE_ENTRIES+=("$entry")
	done
}

# The content Engramma writes: the header carries the checksum of the list, so a
# file edited by hand is recognised and left alone.
worktree_include_content() {
	local digest
	digest="$(printf '%s\n' "$1" | sha256sum)" || return 1
	printf '%s %s\n%s' "$WORKTREE_INCLUDE_HEADER" "${digest%% *}" "$1"
}

# Whether the file is one Engramma wrote and nobody edited since.
is_engramma_worktree_include() {
	local file="$1" header digest
	[[ -f "$file" && ! -L "$file" ]] || return 1
	header="$(head -n 1 -- "$file")" || return 1
	[[ "$header" == "$WORKTREE_INCLUDE_HEADER "* ]] || return 1
	digest="$(tail -n +2 -- "$file" | sha256sum)" || return 1
	[[ "${header##* }" == "${digest%% *}" ]]
}

# Lists Engramma's personal files in .worktreeinclude, so Claude Code and other
# tools that read it copy them into each new worktree of the repo. A file the
# team versions, one with other content, or one edited by hand stays untouched.
ensure_worktree_include() {
	local repo="$1" name="$2" file="$1/$WORKTREE_INCLUDE_FILE" entries expected
	repo_path_untracked "$repo" "$WORKTREE_INCLUDE_FILE" || {
		local status=$?
		if ((status == 1)); then fine "${FILE}$WORKTREE_INCLUDE_FILE${RESET}: versioned by the team, left untouched"; fi
		return 0
	}
	if [[ -e "$file" || -L "$file" ]] && ! is_engramma_worktree_include "$file"; then
		if [[ -f "$file" && ! -L "$file" && "$(head -n 1 -- "$file")" == "$WORKTREE_INCLUDE_HEADER "* ]]; then
			problem "${FILE}$WORKTREE_INCLUDE_FILE${RESET} edited by hand, left untouched ${DIM}(delete it and run eng sync to list the personal files again)${RESET}"
		else
			fine "${FILE}$WORKTREE_INCLUDE_FILE${RESET}: has its own content, left untouched"
		fi
		return 0
	fi
	worktree_include_entries "$repo" "$name"
	if ((${#WORKTREE_INCLUDE_ENTRIES[@]} == 0)); then
		[[ -f "$file" ]] || return 0
		case "$MODE" in
			dry) would "${FILE}$WORKTREE_INCLUDE_FILE${RESET}: no personal files $ICON_ARROW would remove it" ;;
			check) problem "${FILE}$WORKTREE_INCLUDE_FILE${RESET} lists files no longer linked ${DIM}(eng sync removes it)${RESET}" ;;
			*)
				if rm -f -- "$file"; then ok "${FILE}$WORKTREE_INCLUDE_FILE${RESET} removed: no personal files"; else problem "${FILE}$WORKTREE_INCLUDE_FILE${RESET}: removal failed"; fi
				;;
		esac
		return 0
	fi
	entries="$(printf '%s\n' "${WORKTREE_INCLUDE_ENTRIES[@]}")"
	expected="$(worktree_include_content "$entries")" || {
		problem "${FILE}$WORKTREE_INCLUDE_FILE${RESET}: cannot compute the list"
		return 0
	}
	ensure_excluded "$repo" "/$WORKTREE_INCLUDE_FILE" || return 0
	if [[ -f "$file" && "$(cat -- "$file")" == "$expected" ]]; then
		fine "${FILE}$WORKTREE_INCLUDE_FILE${RESET} $ICON_ARROW personal files for new worktrees"
		return 0
	fi
	case "$MODE" in
		dry) would "${FILE}$WORKTREE_INCLUDE_FILE${RESET} $ICON_ARROW personal files for new worktrees" ;;
		check)
			if [[ -f "$file" ]]; then
				problem "${FILE}$WORKTREE_INCLUDE_FILE${RESET} is out of date ${DIM}(eng sync rewrites it)${RESET}"
			else
				problem "${FILE}$WORKTREE_INCLUDE_FILE${RESET} missing: new worktrees miss the personal files ${DIM}(eng sync writes it)${RESET}"
			fi
			;;
		*)
			if write_repo_note "$file" "$expected"; then
				ok "${FILE}$WORKTREE_INCLUDE_FILE${RESET} $ICON_ARROW personal files for new worktrees"
			else
				problem "${FILE}$WORKTREE_INCLUDE_FILE${RESET}: write failed"
			fi
			;;
	esac
	return 0
}

required_env_vars() {
	local files_dir="$WORKSPACE_NOTES_DIR/repo-files/$1"
	[[ -d "$files_dir" ]] || return 0
	find "$files_dir" -maxdepth 1 -type f \( -name 'compose*.y*ml' -o -name 'docker-compose*.y*ml' \) -print0 |
		xargs -0 -r grep -hoE '\$\{[A-Za-z_][A-Za-z0-9_]*(:?[-?=+][^}]*)?\}' |
		grep -vE ':?[-=+]' | sed -E 's/^\$\{([A-Za-z0-9_]+).*/\1/' | sort -u
}

check_repo_env_vars() {
	local repo="$1" name="$2" variable missing=()
	while read -r variable; do
		[[ -n "$variable" ]] || continue
		grep -qE "^[[:space:]]*(export[[:space:]]+)?$variable=.+" "$repo/.env" 2>/dev/null || missing+=("$variable")
	done < <(required_env_vars "$name")

	((${#missing[@]})) || return 0
	if [[ -f "$repo/.env" ]]; then
		problem ".env: missing or empty variables ${REF}${missing[*]}${RESET} ${DIM}(required by repo-files/$name)${RESET}"
	else
		problem ".env missing, needs ${REF}${missing[*]}${RESET} ${DIM}(required by repo-files/$name, recreate it by hand)${RESET}"
	fi
}

ensure_repo_excludes() {
	local repo="$1" name="$2" entry pattern
	while read -r entry pattern; do
		[[ "$entry" == "$name" ]] && ensure_excluded "$repo" "$pattern"
	done < <(read_list_entries "$WORKSPACE_NOTES_DIR/excludes.txt")
}

link_workspace_notes() {
	section "notes"
	if [[ ! -d "$WORKSPACE_DIR" ]]; then
		case "$MODE" in
			dry) would "mkdir $(path "$WORKSPACE_DIR")" ;;
			check) problem "$(path "$WORKSPACE_DIR") does not exist" ;;
			*)
				if mkdir -p -- "$WORKSPACE_DIR"; then
					ok "mkdir $(path "$WORKSPACE_DIR")"
				else
					problem "cannot create $(path "$WORKSPACE_DIR")"
					return
				fi
				;;
		esac
	fi

	local entry
	for entry in .claude docs AGENTS.md mise.toml; do
		repo_agent_file_enabled "$entry" || continue
		[[ -e "$WORKSPACE_NOTES_DIR/$entry" ]] || continue
		ensure_link "$WORKSPACE_NOTES_DIR/$entry" "$WORKSPACE_DIR/$entry" "$entry"
	done
	check_codex_instructions_size "$WORKSPACE_NOTES_DIR/AGENTS.md" "workspace AGENTS.md"

	if agent_enabled claude && [[ -f "$WORKSPACE_DIR/CLAUDE.md" && -f "$WORKSPACE_NOTES_DIR/.claude/CLAUDE.md" ]]; then
		problem "stale CLAUDE.md in the workspace directory: Claude would load the rules twice ${DIM}(delete it by hand)${RESET}"
	fi
}

link_memories() {
	section "Claude memory"
	if [[ "$(workspace_memory_setting)" == on ]]; then
		link_memory _workspace "$WORKSPACE_DIR" "workspace memory"
	fi

	local name directory
	local -A registered=([_workspace]=1)
	while read -r name _; do
		[[ -n "$name" && ! -v 'registered[$name]' ]] || continue
		registered[$name]=1
		link_memory "$name" "$WORKSPACE_DIR/$name" "memory of $name"
	done < <(repo_entries)
	for directory in "$WORKSPACE_NOTES_DIR"/memory/* "$WORKSPACE_NOTES_DIR"/memory/.[!.]*; do
		[[ -e "$directory" || -L "$directory" ]] || continue
		name="${directory##*/}"
		[[ ! -v 'registered[$name]' ]] || continue
		memory_unregistered_scope "$directory" "$WORKSPACE_NAME/$name"
	done
}

link_memory() {
	local key="$1" project_dir="$2" label="$3"
	inventory_memory_scope "$WORKSPACE_NOTES_DIR/memory/$key" "$(claude_memory_dir_for "$project_dir")" "$WORKSPACE_NAME/$key" "$label"
}

link_skills() {
	section "skills"
	link_agent_skills "$CLAUDE_HOME/skills" ""
	report_unversioned_skills
}

link_agent_skills() {
	local destination="$1" label="$2" source link fresh
	for source in "$ENGRAMMA_DIR"/skills/*/; do
		[[ -d "$source" ]] || continue
		source="${source%/}"
		link="$destination/${source##*/}"
		fresh=false
		if [[ "$MODE" == run && ! -e "$link" && ! -L "$link" ]]; then fresh=true; fi
		ensure_link "$source" "$link" "skill ${source##*/}${label:+ ($label)}"
		if $fresh && [[ -L "$link" && "$(readlink -- "$link")" == "$source" ]]; then
			track_installed_file "$link" absent
		fi
	done
	remove_orphan_skill_links "$destination" "${label:+ ($label)}"
}

repo_agent_file_enabled() {
	$EXPLICIT_AGENTS || return 0
	case "$1" in
		.claude | CLAUDE.md | CLAUDE.local.md) agent_enabled claude ;;
		.codex) agent_enabled codex ;;
		.copilot) agent_enabled copilot ;;
		.agents | AGENTS.md | AGENTS.override.md) [[ "$ACTIVE_AGENTS" != none ]] ;;
		*) return 0 ;;
	esac
}

link_shared_repo_context() {
	local repo="$1" name="$2"
	link_repo_context_file "$repo" "$WORKSPACE_NOTES_DIR/AGENTS.md" "$SHARED_WORKSPACE_RULES_FILE" "workspace rules"
	link_repo_context_file "$repo" "$WORKSPACE_NOTES_DIR/repo-notes/$name.md" "$SHARED_REPO_NOTE_FILE" "personal note for agents"
}

link_repo_context_file() {
	local repo="$1" source="$2" file="$3" label="$4" destination="$1/$3"
	[[ -f "$source" ]] || return 0
	if ! repo_path_untracked "$repo" "$file"; then
		problem "$file is already tracked in the repo, leaving the team's file untouched"
		return
	fi
	if [[ -L "$destination" ]]; then
		if [[ "$(readlink "$destination")" != "$source" ]]; then
			problem "$file is linked elsewhere, leaving the link untouched"
			return
		fi
	elif [[ -e "$destination" ]] && ! cmp -s -- "$source" "$destination"; then
		review_conflict "$source" "$destination" && return
		problem "$file already exists and differs, leaving the local copy untouched"
		return
	fi
	ensure_excluded "$repo" "/$file" || return
	ensure_link "$source" "$destination" "$label"
}

# A link left by a skill removed from engramma: only links that point into
# engramma's skills/ and lead nowhere are removed, everything else is untouched.
remove_orphan_skill_links() {
	local dir="$1" where="$2" link target name
	for link in "$dir"/*; do
		[[ -L "$link" ]] || continue
		target="$(readlink "$link")"
		[[ "$target" == "$ENGRAMMA_DIR/skills/"* && ! -e "$target" ]] || continue
		name="$(basename "$link")"
		case "$MODE" in
			dry) would "${REF}skill $name${RESET}$where: is no longer in engramma $ICON_ARROW would remove the symlink" ;;
			check) problem "${REF}skill $name${RESET}$where: is no longer in engramma, symlink left behind ${DIM}(eng sync removes it)${RESET}" ;;
			*)
				rm "$link"
				ok "${REF}skill $name${RESET}$where: is no longer in engramma, symlink removed"
				;;
		esac
	done
}

report_unversioned_skills() {
	local dir name
	for dir in "$CLAUDE_HOME"/skills/*/; do
		dir="${dir%/}"
		name="$(basename "$dir")"
		[[ -f "$dir/SKILL.md" && ! -L "$dir" ]] || continue
		read_list_file "$ENGRAMMA_DIR/skills-ignore.txt" | awk '{ print $1 }' | grep -qxF "$name" && continue
		info "skill $name not versioned ${DIM}(yours: move it to skills/; from a tool: add it to skills-ignore.txt)${RESET}"
	done
}

# A path without its glob ("/a/b/**" is /a/b) and without the punctuation of the
# sentence it was written in.
path_without_pattern() {
	local found="${1%%[*\{]*}"
	echo "${found%%+([.:/])}"
}

# Absolute paths written by hand in engramma (permissions, imports, notes) break
# when engramma moves to a computer with another user. In notes, imports and the
# file permissions of Claude Code (Read, Edit, Write...) ~/ works everywhere and
# is always proposed; a file permission with a single / is relative to its
# settings file, not absolute. Elsewhere in the settings (Bash rules compare the
# text of the command, additionalDirectories does not document ~) there is no
# portable form: those paths are reported only when they do not exist here.
# Memories (written by Claude), merged files (rewritten by their programs) and the
# files of integrations off on this computer are left out.
check_absolute_paths() {
	local file found value rest relative absent source destination integration tokens=()
	local -A seen=() merged=()
	while read -r file; do
		merged["$GLOBAL_DIR/$file"]=1
	done < <(awk '!/^[[:space:]]*#/ && $3 == "merge" { print $1 }' "$GLOBAL_DIR/links.txt" 2>/dev/null)
	# The files of an integration off on this computer hold the paths of the others.
	while read -r source destination rest; do
		read -ra tokens <<<"$rest"
		integration="$(link_integration "${tokens[@]}")"
		[[ -z "$integration" ]] || integration_enabled "$integration" || merged["$GLOBAL_DIR/$source"]=1
	done < <(global_entries)
	while IFS=: read -r file value; do
		[[ -z "${merged[$file]:-}" ]] || continue
		relative="${file#"$ENGRAMMA_DIR/"}" value="${value//\"/}"
		if [[ "$value" =~ ^(Read|Edit|Write|Glob|Grep)\((/{1,2})((home|Users)/[^/]+)(/[^\)]*)?\)$ ]]; then
			found="$(path_without_pattern "/${BASH_REMATCH[3]}${BASH_REMATCH[5]}")"
			[[ -z "${seen[$found]:-}" ]] || continue
			seen[$found]=1
			if [[ "${BASH_REMATCH[2]}" == / ]]; then
				warn "permission ${FILE}$value${RESET} with a single leading /, which Claude Code reads as relative to the settings file: write ${CMD}${BASH_REMATCH[1]}(~${BASH_REMATCH[5]})${RESET} ${DIM}in $relative${RESET}"
			else
				warn "permission ${FILE}$value${RESET} valid only on this computer: write ${CMD}${BASH_REMATCH[1]}(~${BASH_REMATCH[5]})${RESET} ${DIM}in $relative${RESET}"
			fi
			continue
		fi
		[[ "$value" =~ (/(home|Users)/[^[:space:]\'\(\)]+) ]] || continue
		found="$(path_without_pattern "${BASH_REMATCH[1]}")"
		[[ "$found" != *'$'* && -z "${seen[$found]:-}" ]] || continue
		seen[$found]=1
		[[ -e "$found" ]] && continue
		if [[ "$value" == Bash\(* ]]; then
			warn "rule ${FILE}$value${RESET}: ${FILE}$found${RESET} does not exist on this computer ${DIM}(remove it if it was for a one-off command) in $relative${RESET}"
		else
			warn "${FILE}$found${RESET} does not exist on this computer ${DIM}in $relative${RESET}"
		fi
	done < <(grep -rIoE --exclude-dir=.git --exclude-dir=memory --include='*.json' '"[^"]*(/home|/Users)/[^"]*"' "$@" 2>/dev/null | sort -u)
	while IFS=: read -r file found; do
		[[ -z "${merged[$file]:-}" ]] || continue
		found="$(path_without_pattern "$found")"
		[[ "$found" =~ ^/(home|Users)/[^/]+(/.*)?$ && "$found" != *'$'* && -z "${seen[$found]:-}" ]] || continue
		seen[$found]=1
		rest="${BASH_REMATCH[2]}"
		absent=""
		[[ -e "$found" ]] || absent=" ${DIM}· does not exist here${RESET}"
		warn "absolute path ${FILE}$found${RESET}: write ${CMD}~$rest${RESET}$absent ${DIM}in ${file#"$ENGRAMMA_DIR/"}${RESET}"
	done < <(grep -rIoE --exclude-dir=.git --exclude-dir=memory --exclude='*.json' '(/home|/Users)/[^][:space:]"'\''`<>()|,;[]+' "$@" 2>/dev/null | sort -u)
}

# Review only existing regular files discovered by the normal workspace checks.
review_conflict() {
	local archive="$1" computer="$2" status
	[[ "$COMMAND" == resolve && -f "$archive" && -f "$computer" ]] || return 1
	[[ "$(realpath -e -- "$archive")" == "$archive" && "$archive" == "$WORKSPACE_NOTES_DIR/"* &&
		"$(realpath -e -- "$computer")" == "$computer" ]] || return 1
	# A repository can start tracking a personal file after a previous sync.
	if git -C "${computer%/*}" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
		repo_path_untracked "${computer%/*}" "${computer##*/}" || return 1
	fi
	$IS_INTERACTIVE || return 1
	ENGRAMMA_STYLE_ADDED="$GREEN" ENGRAMMA_STYLE_REMOVED="$RED" ENGRAMMA_STYLE_MUTED="$DIM" ENGRAMMA_STYLE_COMMAND="$CMD" \
		ENGRAMMA_STYLE_ERROR="$RED" ENGRAMMA_STYLE_RESET="$RESET" ENGRAMMA_ICON_ERR="$ICON_ERR" \
		python3 "$LIB_DIR/resolve.py" "$archive" "$computer" "$BACKUP_DIR" </dev/tty >/dev/tty
	status=$?
	((status == 0)) || return 1
	ok "Copies agree: $(path "$computer")"
}

# Check MEMORY.md startup limits, combined agent instruction budgets, broken
# local @import / docs/ references, and AGENTS.md / CLAUDE.md coexistence.
check_context_health() {
	local agent enabled=() agents_csv="" budget codex_limit=0
	local entry folder repo_args=() output message suggestion found=false
	for agent in "${KNOWN_AGENTS[@]}"; do
		agent_enabled "$agent" && enabled+=("$agent")
	done
	((${#enabled[@]})) || return 0
	agents_csv="$(IFS=,; printf '%s' "${enabled[*]}")"
	budget="$(config_value context_budget_bytes)"
	if agent_enabled codex; then
		if [[ -z "$CODEX_MAX_BYTES" ]] && ! CODEX_MAX_BYTES="$(codex_instruction_limit)"; then
			CODEX_MAX_BYTES=unknown
		fi
		[[ "$CODEX_MAX_BYTES" =~ ^[0-9]+$ ]] && codex_limit="$CODEX_MAX_BYTES"
	fi
	while IFS= read -r entry; do
		read -r folder _ <<<"$entry"
		case "$folder" in "" | . | .. | .git | _workspace | -* | */* | *[[:cntrl:]]*) continue ;; esac
		[[ -d "$WORKSPACE_DIR/$folder" ]] || continue
		repo_args+=(--repo "$folder=$WORKSPACE_DIR/$folder")
	done < <(selected_repo_entries)
	output="$("$PYTHON" "$LIB_DIR/context_lint.py" \
		--global-dir "$GLOBAL_DIR" \
		--workspace-notes-dir "$WORKSPACE_NOTES_DIR" \
		--workspace-dir "$WORKSPACE_DIR" \
		--agents "$agents_csv" \
		--budget-bytes "$budget" \
		--codex-max-bytes "$codex_limit" \
		--codex-home "$CODEX_HOME_DIR" \
		--requested-repo "${REQUESTED_REPO:-}" \
		"${repo_args[@]}")" || {
		warn "Context health check failed"
		return 0
	}
	while IFS=$'\x1f' read -r message suggestion; do
		[[ -n "$message" ]] || continue
		found=true
		warn "$message"
		[[ -z "$suggestion" ]] || fix_with 60 "$suggestion"
	done <<<"$output"
	$found || fine "context files within limits"
}

