# shellcheck shell=bash
# shellcheck disable=SC2153 # FILE, REF, CMD and the other colors come from lib/theme.sh

ENGRAMMA_FETCH_TIMEOUT_SECONDS=20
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
		engramma_git status --porcelain | wc -l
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
		memory_git_changes ricezione bloccati "aggiornamento remoto non applicato" "$previous...@{upstream}" || true
		return 0
	fi
	memory_git_changes ricezione ricevuti "" "$previous" HEAD || true
	if ! engramma_git diff --quiet "$previous" HEAD -- global skills skills-ignore.txt; then
		ENGRAMMA_GLOBAL_RECEIVED=true
	fi

	stop_activity
	put " engramma: fast-forward di $behind commit da $(engramma_git rev-parse --abbrev-ref '@{upstream}')$BADGE_MARK${BADGES[ok]}"
	ENGRAMMA_UPDATED=$behind
}

report_engramma() {
	check_git_lock "$ENGRAMMA_DIR"
	report_engramma_updates
	report_engramma_unsaved
}

report_project_sync() {
	block "archivio" "$(tilde "$ENGRAMMA_DIR")"
	report_engramma
	block_end

	if [[ "$(readlink -f -- "$ENGRAMMA_SHORT_LINK")" != "$PROGRAM_DIR/bin/sync.sh" ]]; then
		put " Configura la postazione con $(shell_path "$PROGRAM_DIR/bin/sync.sh") setup."
	elif $ENGRAMMA_GLOBAL_RECEIVED; then
		put " Aggiornamenti globali ricevuti. Per applicarli: eng sync global."
	else
		put " Per aggiornare la configurazione della postazione: eng sync global."
	fi
}

report_engramma_updates() {
	if ! has_engramma_remote; then
		info "nessun branch remoto configurato per engramma: aggiornamento automatico non disponibile"
		return
	fi
	if [[ -n "${ENGRAMMA_UPDATED:-}" ]]; then
		ok "fast-forward di $ENGRAMMA_UPDATED commit da upstream"
		return
	fi
	if [[ -z "$ENGRAMMA_FETCH" ]] && $NETWORK_CHECKS; then
		activity "engramma › git fetch"
		if fetch_engramma; then ENGRAMMA_FETCH=ok; else ENGRAMMA_FETCH=failed; fi
	fi
	if [[ "$ENGRAMMA_FETCH" == failed ]]; then
		warn "git fetch fallito: impossibile verificare gli aggiornamenti di engramma; uso la copia locale ${DIM}(controlla rete e chiave SSH)${RESET}"
		return
	fi

	local behind ahead
	behind="$(engramma_count 'HEAD..@{upstream}')"
	ahead="$(engramma_count '@{upstream}..HEAD')"
	local remote_label="sul remoto" suffix=""
	if [[ "$ENGRAMMA_FETCH" != ok ]]; then
		remote_label="nel riferimento Git locale"
		suffix=" · ultimo stato noto"
	fi
	if ((behind && ahead)); then
		problem "engramma: $ahead commit solo su questo computer e $behind solo $remote_label; serve un rebase$suffix"
		fix_with 5 "${CMD}git -C $(tilde "$ENGRAMMA_DIR") pull --rebase && git -C $(tilde "$ENGRAMMA_DIR") push${RESET}"
	elif ((behind)); then
		if [[ "$MODE" == run ]]; then
			warn "engramma: $behind commit sul remoto non applicati; git non ha potuto aggiornare la copia locale"
		else
			warn "engramma: $behind commit $remote_label da scaricare ${DIM}(eng sync aggiorna la copia locale$suffix)${RESET}"
		fi
		next_step 5 "${CMD}git -C $(tilde "$ENGRAMMA_DIR") pull${RESET}"
	else
		fine "allineato al riferimento remoto$suffix"
	fi
}

report_engramma_unsaved() {
	local changed ahead
	changed="$(engramma_changed_files)"
	if ((changed)); then
		if ((changed == 1)); then
			local_work "1 file non committato ${DIM}(gli altri computer non lo vedono)${RESET}"
		else
			local_work "$changed file non committati ${DIM}(gli altri computer non li vedono)${RESET}"
		fi
		fix_with 60 "$(engramma_save_commands)"
	fi
	has_engramma_remote || return 0
	ahead="$(engramma_count '@{upstream}..HEAD')"
	if ((ahead)); then
		local_work "$ahead commit non inviati al remoto"
		fix_with 61 "push di engramma: ${CMD}git -C $(tilde "$ENGRAMMA_DIR") push${RESET}"
	fi
}

# Links that point into another copy of the program are one problem, not one per
# link: they are reported together, with the command that points them here.
ensure_engramma_command() {
	local entry file link target elsewhere=() fix=()
	local wanted=(
		"$PROGRAM_DIR/bin/sync.sh|$ENGRAMMA_COMMAND_LINK|comando engramma"
		"$PROGRAM_DIR/bin/sync.sh|$ENGRAMMA_SHORT_LINK|comando eng"
	)
	for entry in "${ENGRAMMA_COMPLETIONS[@]}"; do
		read -r file link <<<"$entry"
		[[ -f "$PROGRAM_DIR/completions/$file" ]] || continue
		wanted+=("$PROGRAM_DIR/completions/$file|$link|completamento $(basename "$link")")
	done
	for entry in "${wanted[@]}"; do
		IFS='|' read -r file link target <<<"$entry"
		if [[ -L "$link" && "$(readlink "$link")" != "$file" ]]; then
			elsewhere+=("$link")
			fix+=("ln -sfn $(tilde "$file") $(tilde "$link")")
			continue
		fi
		ensure_link "$file" "$link" "$target"
	done
	if ((${#elsewhere[@]})); then
		problem "${REF}eng${RESET} ed ${REF}engramma${RESET} puntano a un'altra copia del programma: $(path "$(dirname "$(dirname "$(readlink "${elsewhere[0]}")")")") ${DIM}(non li tocco)${RESET}"
		fix_with 5 "${CMD}$(printf '%s && ' "${fix[@]}" | sed 's/ && $//')${RESET}"
	fi
	if [[ -L "$ENGRAMMA_COMMAND_LINK" && ":$PATH:" != *":$(dirname "$ENGRAMMA_COMMAND_LINK"):"* ]]; then
		warn "$(path "$(dirname "$ENGRAMMA_COMMAND_LINK")") non è nel PATH: eng ed engramma non si trovano"
	fi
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
			would "rimuoverei il symlink $(path "$link")"
		elif rm -- "$link"; then
			ok "rimosso il symlink $(path "$link")"
		else
			problem "impossibile rimuovere il symlink $(path "$link")"
		fi
	done
}

# One line per thing to know, for Claude Code at the start of a session: nothing
# when engramma is up to date, saved, and its merged settings already agree.
session_start_report() {
	MODE=run
	ENGRAMMA_FETCH_TIMEOUT_SECONDS=8
	load_ssh_agent
	if has_engramma_remote && fetch_engramma; then
		local behind
		behind="$(engramma_count 'HEAD..@{upstream}')"
		if ((behind)); then
			if engramma_git merge --ff-only --quiet '@{upstream}' 2>/dev/null; then
				echo "engramma: scaricati $behind commit dall'altro computer."
			else
				echo "engramma: $behind commit nuovi sul remoto non scaricati (conflitto con modifiche locali o commit non inviati)."
			fi
		fi
	fi

	session_merge_report

	local changed ahead=0
	changed="$(engramma_changed_files)"
	has_engramma_remote && ahead="$(engramma_count '@{upstream}..HEAD')"
	((changed)) && echo "engramma ($ENGRAMMA_DIR): $changed file con modifiche non salvate."
	((ahead)) && echo "engramma ($ENGRAMMA_DIR): $ahead commit non inviati."
	return 0
}

# Merges the settings marked "unisci" in links.txt, without asking anything.
session_merge_report() {
	[[ -n "$PYTHON" ]] && has_global_config || return 0
	local source destination how kind path result applied=() adopted=() conflicts=() failed=()
	while read -r source destination how _; do
		[[ "$how" == unisci && -f "$GLOBAL_DIR/$source" ]] || continue
		destination="$(expand_global_destination "$destination")" || continue
		global_link_enabled "$source" "$destination" || continue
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
				blocked) echo "engramma: merge di $source sospeso. $path." ;;
				*) conflicts+=("${path:-$source}") ;;
			esac
		done <<<"$result"
	done < <(global_entries)

	local IFS=,
	((${#applied[@]})) && echo "engramma: impostazioni portate da engramma su questo computer: ${applied[*]}."
	((${#adopted[@]})) && echo "engramma: impostazioni cambiate su questo computer copiate in engramma: ${adopted[*]}."
	((${#conflicts[@]})) && echo "engramma: impostazioni cambiate sia qui sia in engramma (${conflicts[*]}): l'utente deve lanciare eng setup in un terminale per scegliere."
	((${#failed[@]})) && echo "engramma: merge delle impostazioni non riuscito (${failed[*]}). Riprovare con eng setup."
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
	$other && commands+=("aggiungi e committa manualmente i file di engramma fuori dai workspace in $(tilde "$ENGRAMMA_DIR")")
	local text="" command
	for command in "${commands[@]}"; do
		text+="${text:+ ${DIM}·${RESET} }$command"
	done
	echo "$text"
}

# Work that would be lost by switching computer now, one line per item.
repo_unsaved_work() {
	local repo="$1" changed branch upstream track stashes detached
	changed="$(git -C "$repo" status --porcelain 2>/dev/null | wc -l)"
	((changed == 1)) && echo "1 file non committato"
	((changed > 1)) && echo "$changed file non committati"
	if stashes="$(git -C "$repo" stash list --format=%gd 2>/dev/null)" && [[ -n "$stashes" ]]; then
		local -a entries=()
		mapfile -t entries <<<"$stashes"
		echo "${#entries[@]} stash solo su questo computer"
	fi
	if ! git -C "$repo" symbolic-ref -q HEAD >/dev/null &&
		detached="$(git -C "$repo" rev-list --max-count=1 HEAD --not --branches --remotes 2>/dev/null)" &&
		[[ -n "$detached" ]]; then
		echo "HEAD staccato: commit senza branch locale o remoto nei riferimenti Git di questo computer"
	fi
	while IFS='|' read -r branch upstream track; do
		if [[ -z "$upstream" ]]; then
			is_on_any_remote "$repo" "$branch" || echo "branch $branch solo locale, mai pushato secondo i riferimenti Git di questo computer"
		elif [[ "$track" == *ahead* ]]; then
			echo "branch $branch: $(sed -E 's/.*ahead ([0-9]+).*/\1/' <<<"$track") commit non pushati secondo i riferimenti Git di questo computer"
		fi
	done < <(git -C "$repo" for-each-ref --format='%(refname:lstrip=2)|%(upstream)|%(upstream:track,nobracket)' refs/heads/)
	return 0
}

# A branch without upstream whose commits are all on some remote branch is safe.
is_on_any_remote() {
	[[ -z "$(git -C "$1" rev-list "refs/heads/$2" --not --remotes 2>/dev/null | head -n 1)" ]]
}
