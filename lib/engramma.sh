# shellcheck shell=bash
# shellcheck disable=SC2153 # FILE, REF, CMD and the other colors come from lib/theme.sh

# The archive fetch waits fetch_timeout seconds (eng config), 8 at most at the
# start of a Claude session.
ENGRAMMA_FETCH_TIMEOUT_SECONDS="$(config_value fetch_timeout)"
ENGRAMMA_COMMAND_LINK="$HOME/.local/bin/engramma"
ENGRAMMA_SHORT_LINK="$HOME/.local/bin/eng"
# Completion of the names in the shell: "<file in completions/> <link>". bash-completion
# loads by itself what is in its folder; zsh needs the folder in fpath before compinit.
ENGRAMMA_DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
ENGRAMMA_COMPLETIONS=(
	"eng.bash $ENGRAMMA_DATA_HOME/bash-completion/completions/eng"
	"eng.bash $ENGRAMMA_DATA_HOME/bash-completion/completions/engramma"
	"_eng $ENGRAMMA_DATA_HOME/zsh/site-functions/_eng"
)

engramma_git() {
	git -C "$ENGRAMMA_DIR" "$@"
}

is_engramma_repo() {
	engramma_git rev-parse --git-dir >/dev/null 2>&1
}

has_engramma_remote() {
	engramma_git rev-parse --abbrev-ref '@{upstream}' >/dev/null 2>&1
}

# Never asks for a password: without a working key the download fails at once.
fetch_engramma() {
	GIT_SSH_COMMAND="ssh -o BatchMode=yes -o ConnectTimeout=10" GIT_TERMINAL_PROMPT=0 \
		timeout "$ENGRAMMA_FETCH_TIMEOUT_SECONDS" git -C "$ENGRAMMA_DIR" fetch --quiet 2>/dev/null
}

engramma_count() {
	engramma_git rev-list --count "$1" 2>/dev/null || echo 0
}

engramma_changed_files() {
	if is_engramma_repo; then
		engramma_git status --porcelain --untracked-files=all | wc -l
	else
		echo 0
	fi
}

# Brings the archive up to date without updating or restarting the program.
# The fetch is done once per run: report_engramma reads its outcome.
ENGRAMMA_FETCH=""
ENGRAMMA_GLOBAL_RECEIVED=false

pull_engramma() {
	[[ -z "${ENGRAMMA_UPDATED:-}" && "$MODE" == run ]] || return 0
	has_engramma_remote || return 0
	start_activity
	activity "engramma › git fetch"
	if fetch_engramma; then
		ENGRAMMA_FETCH=ok
	else
		ENGRAMMA_FETCH=failed
		return 0
	fi

	local behind previous
	behind="$(engramma_count 'HEAD..@{upstream}')"
	((behind)) || return 0
	previous="$(engramma_git rev-parse HEAD)" || return 0
	if ! engramma_git merge --ff-only --quiet '@{upstream}' 2>/dev/null; then
		memory_git_changes receive blocked "remote update not applied" "$previous...@{upstream}" || true
		return 0
	fi
	memory_git_changes receive received "" "$previous" HEAD || true
	if ! engramma_git diff --quiet "$previous" HEAD -- global skills skills-ignore.txt; then
		ENGRAMMA_GLOBAL_RECEIVED=true
	fi

	stop_activity
	put " engramma: fast-forward of $(plural "$behind" commit) from $(engramma_git rev-parse --abbrev-ref '@{upstream}')$BADGE_MARK${BADGES[ok]}"
	ENGRAMMA_UPDATED=$behind
}

report_engramma() {
	check_git_lock "$ENGRAMMA_DIR"
	report_engramma_updates
	report_engramma_unsaved
}

report_project_sync() {
	block "archive" "$(tilde "$ENGRAMMA_DIR")"
	check_git_lock "$ENGRAMMA_DIR"
	report_engramma_updates
	# A sync saves and pushes the archive at the end (save_and_send_archive): what
	# stays unsaved or unpushed is reported there, after the push.
	[[ "$MODE" == run ]] || report_engramma_unsaved
	keep_removed_global_links
	block_end

	if [[ "$(readlink -f -- "$ENGRAMMA_SHORT_LINK")" != "$PROGRAM_DIR/bin/sync.sh" ]]; then
		put "   ${DIM}set up this computer:${RESET} ${CMD}$(shell_path "$PROGRAM_DIR/bin/sync.sh") setup${RESET}"
	elif $ENGRAMMA_GLOBAL_RECEIVED; then
		put "   ${DIM}global updates received, to apply them:${RESET} ${CMD}eng sync global${RESET}"
	else
		put "   ${DIM}update the configuration of this computer:${RESET} ${CMD}eng sync global${RESET}"
	fi
}

report_engramma_updates() {
	if ! has_engramma_remote; then
		info "no remote branch configured for engramma: automatic update not available"
		return
	fi
	if [[ -n "${ENGRAMMA_UPDATED:-}" ]]; then
		ok "fast-forward of $(plural "$ENGRAMMA_UPDATED" commit) from upstream"
		return
	fi
	if [[ -z "$ENGRAMMA_FETCH" ]] && $NETWORK_CHECKS; then
		activity "engramma › git fetch"
		if fetch_engramma; then ENGRAMMA_FETCH=ok; else ENGRAMMA_FETCH=failed; fi
	fi
	if [[ "$ENGRAMMA_FETCH" == failed ]]; then
		warn "git fetch failed: cannot check for engramma updates; using the local copy ${DIM}(check network and SSH key)${RESET}"
		return
	fi

	local behind ahead
	behind="$(engramma_count 'HEAD..@{upstream}')"
	ahead="$(engramma_count '@{upstream}..HEAD')"
	local remote_label="on the remote" suffix=""
	if [[ "$ENGRAMMA_FETCH" != ok ]]; then
		remote_label="in the local Git reference"
		suffix=" · last known state"
	fi
	if ((behind && ahead)); then
		problem "engramma: $(plural "$ahead" commit) only on this computer and $behind only $remote_label; a rebase is needed$suffix"
		fix_with 5 "${CMD}git -C $(tilde "$ENGRAMMA_DIR") pull --rebase && git -C $(tilde "$ENGRAMMA_DIR") push${RESET}"
	elif ((behind)); then
		if [[ "$MODE" == run ]]; then
			warn "engramma: $(plural "$behind" commit) on the remote not applied; git could not update the local copy"
		else
			warn "engramma: $(plural "$behind" commit) $remote_label to download ${DIM}(eng sync updates the local copy$suffix)${RESET}"
		fi
		next_step 5 "${CMD}git -C $(tilde "$ENGRAMMA_DIR") pull${RESET}"
	else
		fine "in line with the remote reference$suffix"
	fi
}

report_engramma_unsaved() {
	local changed ahead
	changed="$(engramma_changed_files)"
	if ((changed)); then
		if ((changed == 1)); then
			local_work "1 uncommitted file ${DIM}(other computers cannot see it)${RESET}"
		else
			local_work "$(plural "$changed" "uncommitted file") ${DIM}(other computers cannot see them)${RESET}"
		fi
		fix_with 60 "$(engramma_save_commands)"
	fi
	has_engramma_remote || return 0
	ahead="$(engramma_count '@{upstream}..HEAD')"
	if ((ahead)); then
		local_work "$(plural "$ahead" commit) not pushed to the remote"
		fix_with 61 "push engramma: ${CMD}git -C $(tilde "$ENGRAMMA_DIR") push${RESET}"
	fi
}

# Links that point into another copy of the program are one problem, not one per
# link: they are reported together, with the command that points them here.
ensure_engramma_command() {
	local entry file link target elsewhere=() fix=()
	local wanted=(
		"$PROGRAM_DIR/bin/sync.sh|$ENGRAMMA_COMMAND_LINK|engramma command"
		"$PROGRAM_DIR/bin/sync.sh|$ENGRAMMA_SHORT_LINK|eng command"
	)
	for entry in "${ENGRAMMA_COMPLETIONS[@]}"; do
		read -r file link <<<"$entry"
		[[ -f "$PROGRAM_DIR/completions/$file" ]] || continue
		wanted+=("$PROGRAM_DIR/completions/$file|$link|completion $(basename "$link")")
	done
	for entry in "${wanted[@]}"; do
		IFS='|' read -r file link target <<<"$entry"
		# A link to a copy of the program that no longer exists (a clone deleted
		# after installing the package) moves to this copy.
		if [[ -L "$link" && ! -e "$link" && "$(readlink "$link")" != "$file" ]]; then
			relink_to_this_program "$file" "$link" "$target"
			continue
		fi
		if [[ -L "$link" && "$(readlink "$link")" != "$file" ]]; then
			elsewhere+=("$link")
			fix+=("ln -sfn $(tilde "$file") $(tilde "$link")")
			continue
		fi
		ensure_link "$file" "$link" "$target"
	done
	if ((${#elsewhere[@]})); then
		problem "${REF}eng${RESET} and ${REF}engramma${RESET} point to another copy of the program: $(path "$(dirname "$(dirname "$(readlink "${elsewhere[0]}")")")") ${DIM}(left untouched)${RESET}"
		fix_with 5 "${CMD}$(printf '%s && ' "${fix[@]}" | sed 's/ && $//')${RESET}"
	fi
	if [[ -L "$ENGRAMMA_COMMAND_LINK" && ":$PATH:" != *":$(dirname "$ENGRAMMA_COMMAND_LINK"):"* ]]; then
		warn "$(path "$(dirname "$ENGRAMMA_COMMAND_LINK")") is not in PATH: eng and engramma cannot be found"
	fi
	check_zsh_completion
}

# zsh reads completions only from the folders in fpath when compinit runs, and
# compinit can run before ~/.zshrc (in /etc/zsh/zshrc): ~/.zshenv comes first.
check_zsh_completion() {
	local folder="$ENGRAMMA_DATA_HOME/zsh/site-functions" line
	[[ "$(basename "${SHELL:-bash}")" == zsh && -L "$folder/_eng" ]] || return 0
	if grep -qsE '^[^#]*fpath[^#]*zsh/site-functions' "$HOME/.zshenv" "$HOME/.zprofile" "$HOME/.zshrc"; then
		fine "completion of eng in fpath"
		return 0
	fi
	problem "completion of eng not in fpath: Tab does not complete the commands of eng in zsh"
	# shellcheck disable=SC2016 # the line is written literally, zsh expands it
	line='fpath=("${XDG_DATA_HOME:-$HOME/.local/share}/zsh/site-functions" $fpath)'
	fix_with 22 "${CMD}printf '%s\\n' '$line' >> ~/.zshenv${RESET}, then open a new terminal"
}

relink_to_this_program() {
	local file="$1" link="$2" label="$3" previous
	previous="$(readlink "$link")"
	case "$MODE" in
		dry) would "${REF}$label${RESET}: $(path "$previous") no longer exists, would point to $(path "$file")" ;;
		check)
			problem "${REF}$label${RESET}: points to $(path "$previous"), which no longer exists"
			fix_with 5 "${CMD}$(shell_path "$PROGRAM_DIR/bin/sync.sh") setup${RESET}"
			;;
		*)
			if ln -sfn -- "$file" "$link"; then
				ok "${REF}$label${RESET}: $(path "$previous") no longer exists, now points to $(path "$file")"
			else
				problem "${REF}$label${RESET}: cannot point it to $(path "$file")"
			fi
			;;
	esac
}

# The links would point into the engramma folder about to be deleted.
detach_engramma_command() {
	local link entry file
	local entries=("bin/sync.sh $ENGRAMMA_COMMAND_LINK" "bin/sync.sh $ENGRAMMA_SHORT_LINK")
	for entry in "${ENGRAMMA_COMPLETIONS[@]}"; do
		entries+=("completions/$entry")
	done
	for entry in "${entries[@]}"; do
		read -r file link <<<"$entry"
		[[ -L "$link" && "$(readlink -- "$link")" == "$PROGRAM_DIR/$file" ]] || continue
		if [[ "$MODE" == dry ]]; then
			would "would remove the symlink $(path "$link")"
		elif rm -- "$link"; then
			ok "removed the symlink $(path "$link")"
		else
			problem "cannot remove the symlink $(path "$link")"
		fi
	done
}

# One line per thing to know, for Claude Code at the start of a session: nothing
# when engramma is up to date, saved, and its merged settings already agree.
# session_start = check only fetches and reports; off does nothing; update and
# manual (a hook added by hand) also fast-forward the archive and merge settings.
session_start_report() {
	local setting
	setting="$(config_value session_start)"
	[[ "$setting" != off ]] || return 0
	MODE=run
	((ENGRAMMA_FETCH_TIMEOUT_SECONDS <= 8)) || ENGRAMMA_FETCH_TIMEOUT_SECONDS=8
	load_ssh_agent
	if has_engramma_remote && fetch_engramma; then
		local behind
		behind="$(engramma_count 'HEAD..@{upstream}')"
		if ((behind == 0)); then
			:
		elif [[ "$setting" == check ]]; then
			echo "engramma: $(plural "$behind" "new commit") on the remote, not applied (session_start = check): run eng sync global to receive them."
		elif engramma_git merge --ff-only --quiet '@{upstream}' 2>/dev/null; then
			echo "engramma: downloaded $(plural "$behind" commit) from the other computer."
		else
			echo "engramma: $(plural "$behind" "new commit") on the remote not downloaded (conflict with local changes or unpushed commits)."
		fi
	fi

	if [[ "$setting" != check ]]; then
		session_merge_report
		session_removed_links_report
	fi

	local changed ahead=0
	changed="$(engramma_changed_files)"
	has_engramma_remote && ahead="$(engramma_count '@{upstream}..HEAD')"
	((changed)) && echo "engramma ($ENGRAMMA_DIR): $(plural "$changed" file) with unsaved changes."
	((ahead)) && echo "engramma ($ENGRAMMA_DIR): $(plural "$ahead" commit) not pushed."
	return 0
}

# One line for a status line or a shell prompt: archive files to save (●) and
# commits to push (↑), from local state only. Empty when everything is sent.
status_line() {
	local changed=0 ahead=0 badge=""
	is_engramma_repo || return 0
	changed="$(engramma_changed_files)"
	has_engramma_remote && ahead="$(engramma_count '@{upstream}..HEAD')"
	((changed)) && badge+=" ●$changed"
	((ahead)) && badge+=" ↑$ahead"
	[[ -z "$badge" ]] || echo "engramma$badge"
	return 0
}

# Merges the settings marked "merge" in links.txt, without asking anything.
session_removed_links_report() {
	local result source link
	while IFS=$'\t' read -r result source link; do
		case "$result" in
			kept) echo "engramma: $source was removed from engramma; $(tilde "$link") is now an independent copy of its last version." ;;
			failed) echo "engramma: $source was removed from engramma and its last version could not be restored in $(tilde "$link"). Retry with eng setup." ;;
			uncommitted) echo "engramma: $source is deleted in engramma but not committed; $(tilde "$link") points to nothing." ;;
		esac
	done < <(removed_global_links run)
}

session_merge_report() {
	[[ -n "$PYTHON" ]] && has_global_config || return 0
	local source destination how rest kind path result applied=() adopted=() conflicts=() failed=() tokens=()
	while read -r source destination how rest; do
		[[ "$how" == merge && -f "$GLOBAL_DIR/$source" ]] || continue
		destination="$(expand_global_destination "$destination")" || continue
		read -ra tokens <<<"$rest"
		global_link_enabled "$source" "$destination" "${tokens[@]}" || continue
		[[ -L "$destination" ]] && continue
		if ! result="$(run_json_merge "$GLOBAL_DIR/$source" "$destination" "$ENGRAMMA_STATE_DIR/global/$source" run)"; then
			failed+=("$source")
			continue
		fi
		[[ -n "$result" ]] || continue
		while IFS=$'\t' read -r kind path _; do
			case "$kind" in
				applied) applied+=("$path") ;;
				adopted) adopted+=("$path") ;;
				blocked) echo "engramma: merge of $source suspended. $path." ;;
				*) conflicts+=("${path:-$source}") ;;
			esac
		done <<<"$result"
	done < <(global_entries)

	local IFS=,
	((${#applied[@]})) && echo "engramma: settings brought from engramma to this computer: ${applied[*]}."
	((${#adopted[@]})) && echo "engramma: settings changed on this computer copied into engramma: ${adopted[*]}."
	((${#conflicts[@]})) && echo "engramma: settings changed both here and in engramma (${conflicts[*]}): the user must run eng setup in a terminal to choose."
	((${#failed[@]})) && echo "engramma: settings merge failed (${failed[*]}). Retry with eng setup."
	return 0
}

# The commands that save the changed files of engramma, one per area: a
# workspace, the global part, or a plain commit for the files of engramma itself.
engramma_save_commands() {
	local file areas=() other=false commands=() area
	while IFS= read -r file; do
		file="${file:3}"
		file="${file#\"}"
		case "$file" in
			workspaces/*/*) area="${file#workspaces/}" area="${area%%/*}" ;;
			global/* | skills/*) area=global ;;
			*) other=true; continue ;;
		esac
		[[ " ${areas[*]} " == *" $area "* ]] || areas+=("$area")
	done < <(engramma_git status --porcelain)
	for area in "${areas[@]}"; do
		commands+=("${CMD}eng save $area${RESET}")
	done
	$other && commands+=("add and commit manually the engramma files outside the workspaces in $(tilde "$ENGRAMMA_DIR")")
	local text="" command
	for command in "${commands[@]}"; do
		text+="${text:+ ${DIM}·${RESET} }$command"
	done
	echo "$text"
}

# Work that would be lost by switching computer now, one line per item.
repo_unsaved_work() {
	local repo="$1" changed branch upstream track stashes detached
	changed="$(git -C "$repo" status --porcelain --untracked-files=all 2>/dev/null | wc -l)"
	((changed == 1)) && echo "1 uncommitted file"
	((changed > 1)) && echo "$changed uncommitted files"
	if stashes="$(git -C "$repo" stash list --format=%gd 2>/dev/null)" && [[ -n "$stashes" ]]; then
		local -a entries=()
		mapfile -t entries <<<"$stashes"
		echo "${#entries[@]} stash only on this computer"
	fi
	if ! git -C "$repo" symbolic-ref -q HEAD >/dev/null &&
		detached="$(git -C "$repo" rev-list --max-count=1 HEAD --not --branches --remotes 2>/dev/null)" &&
		[[ -n "$detached" ]]; then
		echo "detached HEAD: commits without a local or remote branch in the Git references of this computer"
	fi
	while IFS='|' read -r branch upstream track; do
		if [[ -z "$upstream" ]]; then
			is_on_any_remote "$repo" "$branch" || echo "branch $branch is local only, never pushed according to the Git references of this computer"
		elif [[ "$track" == gone ]]; then
			is_on_any_remote "$repo" "$branch" || echo "branch $branch: upstream gone; commits only on this computer"
		elif [[ "$track" == *ahead* ]]; then
			echo "branch $branch: $(plural "$(sed -E 's/.*ahead ([0-9]+).*/\1/' <<<"$track")" commit) not pushed according to the Git references of this computer"
		fi
	done < <(git -C "$repo" for-each-ref --format='%(refname:lstrip=2)|%(upstream)|%(upstream:track,nobracket)' refs/heads/)
	return 0
}

# A branch without upstream whose commits are all on some remote branch is safe.
is_on_any_remote() {
	[[ -z "$(git -C "$1" rev-list "refs/heads/$2" --not --remotes 2>/dev/null | head -n 1)" ]]
}
