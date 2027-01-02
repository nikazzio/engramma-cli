# shellcheck shell=bash
# Completion of eng and engramma for bash: commands, workspaces, options.
# Linked by eng into ~/.local/share/bash-completion/completions, which
# bash-completion loads by itself.

# Offers the words that start with the typed text. Words can come from the archive:
# they are compared and quoted, never expanded, so a name cannot run a command.
_eng_offer() {
	local typed="$1" word
	COMPREPLY=()
	for word in "${@:2}"; do
		[[ -n "$word" && "$word" == "$typed"* ]] || continue
		printf -v word '%q' "$word"
		COMPREPLY+=("$word")
	done
}

_eng() {
	local current="${COMP_WORDS[COMP_CWORD]}" previous="${COMP_WORDS[COMP_CWORD - 1]}"
	local command dir words="" offset=1 workspaces=() found=()
	COMPREPLY=()
	local archive_args=()
	command="$(command -v "${COMP_WORDS[0]}")" || return 0
	if [[ "${COMP_WORDS[1]:-}" == --data-dir && $COMP_CWORD -gt 2 ]]; then
		archive_args=(--data-dir "${COMP_WORDS[2]}")
		offset=3
	fi
	dir="$("$command" "${archive_args[@]}" --print-data-dir 2>/dev/null)" || dir=""
	if [[ -n "$dir" ]]; then
		mapfile -t workspaces < <(cd "$dir/workspaces" 2>/dev/null && for entry in */; do [[ -d "$entry" ]] && printf '%s\n' "${entry%/}"; done)
	fi
	case "$previous" in
		--repo)
			local workspace="${COMP_WORDS[offset + 1]}"
			mapfile -t found < <("$command" "${archive_args[@]}" --manifest-candidates repos "$workspace" 2>/dev/null)
			_eng_offer "$current" "${found[@]}"
			return 0
			;;
		--path | --data-dir)
			mapfile -t COMPREPLY < <(compgen -d -- "$current")
			return 0
			;;
		--agents)
			local prefix="" agent
			[[ "$current" != *,* ]] || prefix="${current%,*},"
			local choices=(claude codex copilot)
			[[ -n "$prefix" ]] || choices+=(none)
			for agent in "${choices[@]}"; do
				[[ ",$prefix" == *",$agent,"* ]] && continue
				[[ "$prefix$agent" == "$current"* ]] && COMPREPLY+=("$prefix$agent")
			done
			return 0
			;;
		--claude-memory)
			_eng_offer "$current" on off
			return 0
			;;
		--session-start)
			_eng_offer "$current" off check update
			return 0
			;;
		--integrations)
			mapfile -t found < <("$command" "${archive_args[@]}" --manifest-candidates integrations 2>/dev/null)
			_eng_offer "$current" all none "${found[@]}"
			return 0
			;;
		-j | --jobs) return 0 ;;
		--color)
			_eng_offer "$current" auto always never
			return 0
			;;
		--workspace)
			_eng_offer "$current" "${workspaces[@]}"
			return 0
			;;
		--scope)
			_eng_offer "$current" all instructions notes memory
			return 0
			;;
		--run)
			mapfile -t found < <("$command" log browse --ids 2>/dev/null | cut -f1)
			_eng_offer "$current" "${found[@]}"
			return 0
			;;
		--limit) return 0 ;;
	esac
	if [[ "$current" == -* ]]; then
		words="--version --timings --plain --color --non-interactive -h --help"
		if ((COMP_CWORD == offset)); then
			words+=" -v --verbose --local --browse --json"
			((offset == 1)) && words+=" --data-dir"
		else
			case "${COMP_WORDS[offset]}" in
				save)
					words+=" -n --dry-run --json --no-push --require-push --push-only"
					[[ "${COMP_WORDS[offset + 1]}" == --push-only ]] && words+=" --run"
					;;
				log)
					if [[ "${COMP_WORDS[offset + 1]}" == browse ]]; then
						words+=" --ids"
					else
						words+=" -v --verbose"
					fi
					;;
				sync) words+=" -v --verbose -n --dry-run -y --yes --local --browse --json --select --path --repo -j --jobs --prune" ;;
				setup) words+=" -v --verbose -y --yes -n --dry-run --agents --claude-memory --session-start --integrations" ;;
				detach)
					words+=" -v --verbose -y --yes -n --dry-run"
					[[ "${COMP_WORDS[offset + 1]}" == all ]] && words+=" --uninstall"
					;;
				init) words+=" -n --dry-run" ;;
				check) words+=" -v --verbose --local --browse --select --repo --json" ;;
				shared) words+=" -v --verbose --local --browse --json" ;;
				list) words+=" --json" ;;
				diff) words+=" --patch --json --repo" ;;
				receive | repair) words+=" -n --dry-run --json" ;;
				update) words+=" -n --dry-run -y --yes" ;;
				conflicts) words+=" --keep" ;;
				search) words+=" --workspace --scope --limit --json" ;;
				status) words+=" --json --browse --short -v --verbose" ;;
				config) words+=" --all --shared" ;;
			esac
		fi
	elif ((COMP_CWORD == offset)); then
		words="app check sync setup init detach list integrations agents save note changes search diff receive repair conflicts update new add log config status help shared"
		found=("${workspaces[@]}")
	elif [[ "${COMP_WORDS[offset]}" == app ]]; then
		((COMP_CWORD == offset + 1)) && words="sync check log settings context search note update help"
	elif [[ "${COMP_WORDS[offset]}" == log ]]; then
		((COMP_CWORD == offset + 1)) || return 0
		words="browse"
		mapfile -t found < <("$command" log browse --ids 2>/dev/null | cut -f1)
	elif [[ "${COMP_WORDS[offset]}" == detach ]]; then
		words="all shared"
		found=("${workspaces[@]}")
	elif [[ "${COMP_WORDS[offset]}" =~ ^(save|sync|check|diff|conflicts)$ ]]; then
		words="shared"
		found=("${workspaces[@]}")
		[[ "${COMP_WORDS[offset]}" =~ ^(sync|check)$ ]] && found+=(tools)
	elif [[ "${COMP_WORDS[offset]}" =~ ^(init|setup)$ ]]; then
		mapfile -t COMPREPLY < <(compgen -d -- "$current")
		return 0
	elif [[ "${COMP_WORDS[offset]}" == config ]]; then
		case "$((COMP_CWORD - offset)):${COMP_WORDS[offset + 1]}" in
			1:*) words="path get set unset edit --all" ;;
			2:get | 2:set | 2:unset) mapfile -t found < <("$command" --config-candidates 2>/dev/null) ;;
			3:set) mapfile -t found < <("$command" --config-candidates "${COMP_WORDS[offset + 2]}" 2>/dev/null) ;;
			*) return 0 ;;
		esac
	elif [[ "${COMP_WORDS[offset]}" =~ ^(new|log|status|integrations|agents|help)$ ]] || { [[ "${COMP_WORDS[offset]}" == add ]] && ((COMP_CWORD > offset + 1)); }; then
		return 0
	else
		found=("${workspaces[@]}")
	fi
	local options
	read -ra options <<<"$words"
	_eng_offer "$current" "${options[@]}" "${found[@]}"
}

complete -F _eng eng engramma
