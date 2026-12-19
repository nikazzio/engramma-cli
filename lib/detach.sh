# shellcheck shell=bash
# shellcheck disable=SC2153 # FILE, REF, CMD and the other colors come from lib/theme.sh

detach_link() {
	local link="$1" label="$2" expected="${3:-}" repo="${4:-}" target staging
	[[ -L "$link" ]] && target="$(readlink -- "$link")" || return 0
	[[ "$target" == "$ENGRAMMA_DIR/"* && ( -z "$expected" || "$target" == "$expected" ) ]] || return 0
	if skip_uninstall_link "$link"; then return 0; fi
	if [[ -n "$repo" ]] && ! repo_path_untracked "$repo" "${link#"$repo"/}"; then
		problem "$label: cannot detach a team file, leaving the link untouched"
		return
	fi

	if [[ ! -e "$target" ]]; then
		problem "${REF}$label${RESET}: broken symlink to $(path "$target"), leaving it"
		return
	fi

	if [[ "$MODE" == dry ]]; then
		would "${REF}$label${RESET}: symlink $ICON_ARROW copy of $(path "$target")"
		return
	fi

	staging="$(mktemp -d -- "$link.engramma-XXXXXXXX")" || { problem "${REF}$label${RESET}: cannot prepare the copy"; return; }
	if ! cp -aH -- "$target" "$staging/copy" || ! diff -qr --no-dereference -- "$target" "$staging/copy" >/dev/null; then
		rm -rf -- "$staging"
		problem "${REF}$label${RESET}: copy failed, the symlink stays"
		return
	fi
	# A directory cannot replace a symlink with rename. Keep the original
	# beside the finished copy until the directory is in place.
	if [[ -d "$staging/copy" ]]; then
		if ! mv -T -- "$link" "$staging/original"; then
			rm -rf -- "$staging"
			problem "${REF}$label${RESET}: cannot move the symlink"
			return
		fi
		if ! mv -Tn -- "$staging/copy" "$link" || [[ -e "$staging/copy" ]]; then
			if ln -sT -- "$target" "$link"; then
				rm -rf -- "$staging"
				problem "${REF}$label${RESET}: replacement failed, symlink restored"
			else
				problem "${REF}$label${RESET}: replacement failed, original link in $(path "$staging/original")"
			fi
			return
		fi
	elif ! mv -T -- "$staging/copy" "$link"; then
		rm -rf -- "$staging"
		problem "${REF}$label${RESET}: replacement failed, the symlink stays"
		return
	fi
	rm -rf -- "$staging"
	ok "${REF}$label${RESET}: symlink $ICON_ARROW independent copy"
}

detach_repo_link() {
	detach_link "$1/$2" "$3" "${4:-}" "$1"
}

detach_repo_note() {
	local repo="$1" name="$2"
	local note="$WORKSPACE_NOTES_DIR/repo-notes/$name.md"
	local file="$repo/$REPO_NOTE_FILE" staging current

	[[ -f "$file" && ! -L "$file" && -f "$note" ]] || return 0
	current="$(cat -- "$file")"
	is_repo_note_import "$current" "$note" || return 0
	if ! repo_path_untracked "$repo" "$REPO_NOTE_FILE"; then
		problem "$REPO_NOTE_FILE: cannot detach a team file, leaving the note untouched"
		return
	fi

	if [[ "$MODE" == dry ]]; then
		would "${FILE}$REPO_NOTE_FILE${RESET}: @import $ICON_ARROW note text"
		return
	fi

	staging="$(mktemp -d -- "$file.engramma-XXXXXXXX")" || { problem "${FILE}$REPO_NOTE_FILE${RESET}: cannot prepare the note"; return; }
	# The copy keeps the AGENTS.md import, so Claude still reads the team rules.
	if ! { if [[ "$current" == @AGENTS.md$'\n'* ]]; then printf '@AGENTS.md\n\n'; fi; cat -- "$note"; } >"$staging/copy" \
		|| ! mv -T -- "$staging/copy" "$file"; then
		rm -rf -- "$staging"
		problem "${FILE}$REPO_NOTE_FILE${RESET}: note copy failed, the original reference stays"
		return
	fi
	rmdir -- "$staging"
	ok "${FILE}$REPO_NOTE_FILE${RESET}: @import $ICON_ARROW note text"
}

detach_repo_files() {
	project_skills "$1" "$2" detach
	local repo="$1" name="$2" source
	local files_dir="$WORKSPACE_NOTES_DIR/repo-files/$name"
	[[ -d "$files_dir" ]] || return 0

	for source in "$files_dir"/* "$files_dir"/.[!.]*; do
		[[ -e "$source" ]] || continue
		detach_repo_link "$repo" "${source##*/}" "${source##*/}" "$source"
	done
}

detach_workspace() {
	local entry name

	section "notes"
	for entry in .claude docs AGENTS.md mise.toml; do
		detach_link "$WORKSPACE_DIR/$entry" "$entry" "$WORKSPACE_NOTES_DIR/$entry"
	done

	section "Claude memory"
	detach_workspace_memory _workspace "$WORKSPACE_DIR" "workspace memory"
	while read -r name _; do
		detach_workspace_memory "$name" "$WORKSPACE_DIR/$name" "memory of $name"
	done < <(repo_entries)

	while read -r name _; do
		[[ -e "$WORKSPACE_DIR/$name/.git" ]] || continue
		repo_begin "$name"
		detach_repo_note "$WORKSPACE_DIR/$name" "$name"
		detach_repo_link "$WORKSPACE_DIR/$name" "$SHARED_REPO_NOTE_FILE" "personal note for agents"
		detach_repo_link "$WORKSPACE_DIR/$name" "$SHARED_WORKSPACE_RULES_FILE" "workspace rules"
		detach_repo_files "$WORKSPACE_DIR/$name" "$name"
	done < <(repo_entries)
}

detach_workspace_memory() {
	local name="$1" project="$2" label="$3" link
	link="$(claude_memory_dir_for "$project")"
	detach_link "$link" "$label" "$WORKSPACE_NOTES_DIR/memory/$name"
}

detach_skills() {
	local dir
	section "skill"
	for dir in "$CLAUDE_HOME"/skills/* "$CODEX_SKILLS_DIR"/* "$COPILOT_HOME_DIR"/skills/*; do
		detach_link "$dir" "skill $(basename "$dir")"
	done
}

# Scan linked memories on this workstation, including their old locations
# after relocating a repo or workspace.
detach_archive_memories() {
	local entry target
	for entry in "$CLAUDE_HOME"/projects/*/memory; do
		[[ -L "$entry" ]] || continue
		target="$(readlink "$entry")"
		case "$target" in
			"$ENGRAMMA_DIR"/workspaces/*/memory/*)
				detach_link "$entry" "Claude memory in $(tilde "$entry")"
				;;
		esac
	done
}

detach_agent_configuration() {
	local agent="$1" source destination entry root
	while read -r source destination _; do
		destination="$(expand_global_destination "$destination")" || continue
		[[ "$(global_link_agent "$source" "$destination")" == "$agent" ]] || continue
		detach_link "$destination" "$source"
	done < <(global_entries)
	case "$agent" in
		claude) root="$CLAUDE_HOME/skills" ;;
		codex) root="$CODEX_SKILLS_DIR" ;;
		copilot) root="$COPILOT_HOME_DIR/skills" ;;
	esac
	for entry in "$root"/*; do
		detach_link "$entry" "skill ${entry##*/} ($agent)"
	done
	detach_workspace_agent_files "$agent"
}

detach_workspace_agent_files() {
	local agent="$1" notes name repo filename
	for notes in "$ENGRAMMA_DIR"/workspaces/*/; do
		[[ -d "$notes" ]] || continue
		load_workspace "$(basename "$notes")"
		case "$agent" in
			claude) detach_link "$WORKSPACE_DIR/.claude" "workspace Claude configuration" "$WORKSPACE_NOTES_DIR/.claude" ;;
			shared) detach_link "$WORKSPACE_DIR/AGENTS.md" "workspace rules" "$WORKSPACE_NOTES_DIR/AGENTS.md" ;;
		esac
		while read -r name _; do
			repo="$WORKSPACE_DIR/$name"
			[[ -e "$repo/.git" ]] || continue
			case "$agent" in
				claude)
					detach_repo_note "$repo" "$name"
					for filename in .claude CLAUDE.md CLAUDE.local.md; do detach_repo_link "$repo" "$filename" "$filename" "$WORKSPACE_NOTES_DIR/repo-files/$name/$filename"; done
					;;
				codex) detach_repo_link "$repo" .codex "Codex configuration" "$WORKSPACE_NOTES_DIR/repo-files/$name/.codex" ;;
				copilot) detach_repo_link "$repo" .copilot "Copilot configuration" "$WORKSPACE_NOTES_DIR/repo-files/$name/.copilot" ;;
				shared)
					project_skills "$repo" "$name" detach
					for filename in .agents AGENTS.md AGENTS.override.md; do detach_repo_link "$repo" "$filename" "$filename" "$WORKSPACE_NOTES_DIR/repo-files/$name/$filename"; done
					;&
				context)
					detach_repo_link "$repo" "$SHARED_REPO_NOTE_FILE" "personal note for agents" "$WORKSPACE_NOTES_DIR/repo-notes/$name.md"
					detach_repo_link "$repo" "$SHARED_WORKSPACE_RULES_FILE" "workspace rules" "$WORKSPACE_NOTES_DIR/AGENTS.md"
					;;
			esac
		done < <(repo_entries)
	done
}
