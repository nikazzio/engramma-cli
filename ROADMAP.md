# Roadmap

## Release plan

Engramma should help someone resume work on another computer. Within five seconds of opening the dashboard, they should be able to identify what needs attention, where it belongs and which action is safe. This is a usability target to test on sample data.

| Milestone | Question it should answer | Completion test |
|---|---|---|
| [Beta.13](https://github.com/nikazzio/engramma-cli/milestone/1) | What am I acting on? | Select one repository, check it, review its files and repeat a sync safely. |
| [Beta.14](https://github.com/nikazzio/engramma-cli/milestone/2) | Where do I need to act? | Find the affected repository from Overview, reopen the finding after restart and identify a slow step. |
| [Beta.15](https://github.com/nikazzio/engramma-cli/milestone/3) | What will this fix change? | Preview one repair, cancel or apply it, then verify the result and recovery path. |
| [Beta.16](https://github.com/nikazzio/engramma-cli/milestone/4) | What changed on my other computer? | Start a session and see the relevant changes once. |
| [Beta.17](https://github.com/nikazzio/engramma-cli/milestone/5) | Which configuration travels with me? | Sync two computers with different local overrides and preserve both. |
| 0.1.0 | Can I rely on this every day? | Pass package, recovery and daily-use checks across supported platforms. |

### Rules for every beta

- **One operation per action.** The app and CLI use the same Rust operation, scope, confirmation rules and outcome. Cover each action in `tests/parity.bats` and classify each command in `tests/commands.bats`. Keep plain, piped and versioned JSON output usable without a terminal.
- **Repeat safely.** With identical inputs and unchanged remotes, a second successful sync, setup or repair must propose no further changes. Compare managed file contents, modification times, links, branches and commit IDs across CLI → app and app → CLI runs. Logs, fetched references and diagnostic timestamps can advance. Test retries separately from intentional repeated actions such as adding a note.
- **Protect work.** Preview the exact target and effects. Cancel without changing managed data. Revalidate before writing, preserve originals on failure and stop for a new decision when versions diverge. A retry of a failed push sends the existing commit.
- **Test the experience.** Use isolated homes, fictitious archives and local remotes. Exercise wide terminals, 80×24 and 55×12 without color. Check keyboard navigation, long names, filtering, cancellation and return to the same selection. Use the compiled executable for recordings.

### Beta.13 — Make scope and progress clear

Released as [v0.1.0-beta.13](https://github.com/nikazzio/engramma-cli/releases/tag/v0.1.0-beta.13). [PR #99](https://github.com/nikazzio/engramma-cli/pull/99), [PR #100](https://github.com/nikazzio/engramma-cli/pull/100) and [PR #102](https://github.com/nikazzio/engramma-cli/pull/102) shipped the dashboard, progress and inspector changes. See [#94](https://github.com/nikazzio/engramma-cli/issues/94) for the original cases and [PR #103](https://github.com/nikazzio/engramma-cli/pull/103) for the acceptance record.

- [x] Inspect code and archive files by direction with Right or `eng diff <workspace> --repo <folder> --patch`. Keep private text behind an explicit action.
- [x] Use Space from the file list to open a diff, Left and Right to switch files and Esc to return to the selected file. Explain file markers in the detail column.
- [x] Separate file inspection from **Archive actions**. Preview the selected operation, its commit scope and the remote destination before confirming a write.
- [x] Refresh the tree before showing sync results. Show one row for a single checkout and keep Esc and the run log visible. Verify the clone of `labs/prototype` in the isolated demo.
- [x] Manual UX acceptance passed for the dashboard and terminal workflows in [PR #102](https://github.com/nikazzio/engramma-cli/pull/102).
- [x] Verify sync scope, a clean repeat and a rejected push. Cancel a sync preview and return from a diff to the selected file at 155×42, 80×24 and 55×12.
- [x] Separate archive, computer, workspaces and tools visually. Distinguish project code from private archive edits. Keep global counts in the header and show the selected target's pending paths, checkout state and own run history in the panel. Show unknown state explicitly.
- [x] Keep the tree visible during checks when space permits. Retain the finding, its owner, impact and next step when returning to the row in the same session. For an unindexed Claude memory, name the note, the index path and an example link.
- [x] Scope archive review to the selection, including an explicit empty state. Require a wider review if a workspace commit would include hidden files. Explain when sending or receiving affects the whole archive.
- [x] In `eng sync shared`, name small changes in the plan and result, show the active phase and elapsed time during slow work, and give answers a separate line. Distinguish a plan awaiting approval, an unchanged run, an applied change and a partial failure. Lead details with changes and unresolved work.
- [x] Show release lookup, download, verification, unpacking and installation in both update interfaces. Name the failing step and keep static progress readable in a pipe or with `--plain`. [#98](https://github.com/nikazzio/engramma-cli/issues/98)
- [x] Rehearse a workspace with two repositories, an unrelated archive edit and a slow plugin. Verify that a clean sibling stays clear, that backing out preserves the warning, and that repeating sync produces no managed changes.
- [x] Update `scripts/screenshots.tape` to open the diff from the file list with Space. Refresh the app and CLI recordings and stills. Verify that the repository preview shows no archive transfer and the CLI identifies the checkout and local context.

### Beta.14 — Find the next action from Overview

[PR #107](https://github.com/nikazzio/engramma-cli/pull/107) covers the local Overview and navigation. [PR #109](https://github.com/nikazzio/engramma-cli/pull/109) covers retained findings. [PR #110](https://github.com/nikazzio/engramma-cli/pull/110) covers dashboard navigation, adjustable columns, performance measurements and confirmation before downloading program updates. Use the same evidence for Overview, the selected row and the CLI so that counts and suggested actions agree.

- [ ] After the column roles are stable, support dragging the dashboard dividers on terminals with mouse reporting. Keep keyboard navigation available, preserve minimum widths and remember proportions locally. Fall back to the automatic layout when space is limited.
- [x] Open **Overview** outside a registered checkout. Keep direct entry on the current repository inside a checkout. Render local data immediately and scan in the background. Opening, filtering and navigating must never fetch, write managed files or approve an action.
- [x] Order local findings by the action required and show the owner, cause, effect and available shortcut.
- [ ] Check priority and deduplication across local and retained findings. Show blocked work and decisions first, then available updates and unsaved context. Each row names its owner, cause, impact, age and next action. Count a finding once even when it appears at several levels.
- [x] Jump from a finding to its repository, scoped sync preview, archive diff or existing repair. Return to the same filter, selection and scroll position. Keep machine-wide actions explicitly labelled and separate from row actions.
- [ ] Retain the latest findings locally across restarts, keyed by archive, workstation, target and check type. Store only the metadata needed to reconstruct a safe summary. Exclude note contents, credentials and private command output. Define retention and clear obsolete entries when a target disappears.
- [ ] Distinguish local observations, last successful remote comparison, stale results and failed checks. A successful recheck clears resolved findings only for the scope it covered. A failed fetch leaves the last known state visible with its age. Recheck the affected scope after sync.
- [ ] Measure startup, time to first useful result and sync phases for Git, filesystem work, agents, plugins and mise. Separate prompt wait time from execution. Expose timings on demand in both interfaces. Extend [the benchmark](scripts/benchmark.sh) from 2 and 20 repositories to a 50+ repository fixture. Record cold and warm runs before choosing performance budgets.
- [x] Provide `make app SAMPLE=large` with 12 workspaces and 55 repositories. Verify the blocked checkout appears first without color.
- [ ] Ask a user to identify the blocked checkout and first safe action within five seconds. Restart offline, switch archives, fix one repository and confirm that unrelated findings survive. Inject a slow plugin and verify that the reported phase accounts for the wait.

### Beta.15 — Preview repairs and recover from conflicts

Start with native Claude memory. Offer a repair only when the target and proposed edit can be verified from current data.

- [ ] Link one unlisted note from its repository's `MEMORY.md`. Show the exact patch and destination. Recognize existing references, preserve formatting and unrelated entries, and never delete a note as part of this repair.
- [ ] Give each finding a preview, a manual alternative and a way to leave it unresolved. If a user dismisses a finding, keep that choice local, make it reversible and resurface it when the underlying evidence changes. Never hide a blocking conflict.
- [ ] Extend existing conflict review with the affected paths or JSON keys, both versions, backup location and consequences of each choice. Keep the decision per file or key. Leave ambiguous cases for manual review.
- [ ] Verify the reviewed inputs immediately before applying. Stop on concurrent edits, failed backups or changed destinations. After a successful repair, rerun the smallest relevant check and show what remains. Keep saving and sending separate from a local edit.
- [ ] Exercise cancellation, interruption, a changed index, a missing note, a failed backup and a rejected push. Verify that a second repair adds no duplicate link, that unrelated keys survive and that the CLI and app produce the same result.

### Beta.16 — Summarize changes at session start

The session-start digest moves from beta.13. Optional session-end saves remain after 0.1.0. [#53](https://github.com/nikazzio/engramma-cli/issues/53)

- [ ] Summarize changed instructions, notes, Claude memory and relevant shared files since the last successful comparison. Group by workspace and repository. Distinguish incoming changes from updates already applied.
- [ ] Define the first-run baseline, output limit and how to inspect the full list. Respect `session_start` modes and memory preferences. Keep file contents and unrelated projects out of the digest.
- [ ] Rehearse two computers. An unchanged session produces no repeated digest. An offline or interrupted run preserves the previous baseline so a later successful comparison still reports missed changes.

### Beta.17 — Configure once, use everywhere

The configuration work moves from beta.14 and uses the preview and recovery rules established in beta.15.

- [ ] Declare MCP servers once for Claude Code, Codex and GitHub Copilot CLI. Preview changes per active agent, respect workstation filters and preserve hand-written entries and local secrets. [#51](https://github.com/nikazzio/engramma-cli/issues/51)
- [ ] Record the origin, version and content hash of external skills. Report missing or modified skills in `eng check` and leave installation to the existing installers. [#55](https://github.com/nikazzio/engramma-cli/issues/55)
- [ ] Review the remaining settings against demonstrated use cases. Document defaults, precedence, effective value and source for each addition. Test local overrides and removal of shared defaults. [#43](https://github.com/nikazzio/engramma-cli/issues/43)
- [ ] Sync two isolated workstations with different agents and overrides. Confirm that a second sync makes no changes, a manually edited entry survives and a modified skill is reported before linking.

### 0.1.0 — First stable release

Freeze features after beta.17. Release when the following checks pass.

- [ ] Resolve regressions from beta.13 through beta.17. Rehearse the full path from Overview to a confirmed repair, sync, restart and second sync.
- [ ] Install, upgrade, recover and uninstall the published packages from scratch on each supported platform. Verify retained backups and archive separation. [#29](https://github.com/nikazzio/engramma-cli/issues/29)
- [ ] Review the README, guides, command help and terminal recordings with a first-time user.
- [ ] Run the release candidate on the maintainer's computers for several weeks without serious problems. Keep the remaining backlog below out of the stable release.

## Later work

1. **Save at the end of a session.** Verify timing and recovery before enabling optional session-end saves. [#53](https://github.com/nikazzio/engramma-cli/issues/53)
2. **Encrypt selected archive files.** Define key management and the behavior of diff and search. Integrate `age` with check, sync and save, and verify that missing keys preserve originals and prevent plaintext commits. [#56](https://github.com/nikazzio/engramma-cli/issues/56)
3. **Extend agents and platforms.** Verify the build, installer and system commands on macOS. Verify native instruction and skill loading before adding the OpenCode and Gemini CLI adapters. [#59](https://github.com/nikazzio/engramma-cli/issues/59)
4. **Workspace index and relationships.** Add a short index of the workspaces, declared relationships and a command that shows one workspace if agents with the search rule still miss context that the archive has. [#39](https://github.com/nikazzio/engramma-cli/issues/39)
5. **Animated mascot.** Add the companion and the scan transition to the context panel. [#76](https://github.com/nikazzio/engramma-cli/issues/76)

## Terminal experience

The command menu, interactive reports, scope selection and log history shipped in beta.8 via [#78](https://github.com/nikazzio/engramma-cli/issues/78). The settings editor [#75](https://github.com/nikazzio/engramma-cli/issues/75) uses the same navigation. The mascot and scan transition are tracked in [#76](https://github.com/nikazzio/engramma-cli/issues/76).

## Future exploration

- **More agent memory.** Study Codex memory formats and Copilot account selection and recovery after a partial push.
- **Layered archives.** A team archive for shared rules and skills, with a personal archive on top.
- **Sync operations.** Explore updating the Git checkout on its own when local archive notes are still under review.

## In use

| Capability | Automated coverage |
|---|---|
| One sync and one check | Everything on the computer, one workspace, or the shared files, with the same steps in the shell and in the app. Each finding that a check gives to sync is solved by the sync it names. |
| Guided setup | Preview, confirmation, cancellation, and repeat setup on an isolated workstation |
| Destination checks | Wrong remotes, contested paths, worktrees, and manifests received from the archive |
| Safe writes | Failed exclusions and settings writes, team note protection, and retry |
| Settings and memory reporting | Isolated merge bases, value-free logs, and retry of earlier archive commits |
| Uninstall | Preview, removal, retry, and reinstall from another clone with edits, concurrent writes, and dirty checkouts protected |
| Checkout and detach | Detached checkouts, stash reporting, and memory copies at moved paths |
| Compatibility rehearsal | Switch, interruption, retry, and rollback with a fake legacy archive |
| Sync one repository | Preview, checkout update, and an archive commit limited to that repository |
| Archive files | `engramma.toml` and `workspace.toml`: errors with file, line and key, one wrong workspace apart from the others, and a format version that older releases leave alone |
| Configuration | `eng config` values and origins, values shared by every computer, unknown keys and invalid values reported by `eng check` |
| Documentation and packaging | Runnable demo script, strict documentation build, and first-use test from the extracted package |
| Releases | release-please versions and changelog; the package is checked before the release and the site are published |
| Machine-readable output | Versioned JSON for check, status, list, search, diff, sync, receive, save and repair. The status in each document matches the exit code. |
| Command rules | Every command is covered by a shared set of rules: a plan and a question before many changes, a preview for single changes, no writes from reading commands. |
| App and CLI parity | Each app action and its command produce the same result on isolated archives. |

## Everyday use

- `eng diff`, `eng conflicts`, `eng note`, and `eng changes` support workspace review.
- Archive commits scan for private keys and common provider credentials. `eng update` verifies release packages.
- `eng search` finds context across workspaces. The MCP plugin can search and read that context.
- `eng` prints a quick local check, and `eng check` also contacts the remotes. `eng sync` shows its plan and asks before applying it. `eng app` opens Overview or selects the current repository. `make app` opens the current source on sample data. See the [navigation design](design/terminal-app.md). App screens share a list, its details and a command bar. Use `--select` to choose a workspace or repository before running.
- `eng log` prints the latest run. Use `eng log browse` to read earlier runs from the local rotation.
- `eng status --short` supplies prompt counts. Use `eng status -v` for the comparison table and `eng status --browse` for interactive project details.
- The optional Claude Code and Codex plugin offers local project discovery, archive status, checks, previews, notes and saves through MCP.
- Sync lists personal files in `.worktreeinclude`, so new worktrees created by Claude Code receive them.
- The [performance benchmark](docs/development.md#performance) measures cold and warm runs with 2, 20 and 55 repositories.

## Rust distribution

- [PR #70](https://github.com/nikazzio/engramma-cli/pull/70) builds static Linux packages for x86-64 and ARM64. [The Bash snapshot](https://github.com/nikazzio/engramma-cli/tree/archive/bash-beta6) preserves the previous implementation.
- [Release acceptance](https://github.com/nikazzio/engramma-cli/issues/29) covers published packages and workstation rollout. An isolated Linux x86-64 installation passed the [beta.7](https://github.com/nikazzio/engramma-cli/releases/tag/v0.1.0-beta.7) to [beta.8](https://github.com/nikazzio/engramma-cli/releases/tag/v0.1.0-beta.8) upgrade, manual recovery from the retained backup and a second upgrade.

## Delivered through beta.12

### Beta.9 — Reliability and compatibility

- [x] Verify repository skill discovery, shared worktree memory and `autoMemoryDirectory` at startup with isolated Claude Code 2.1.355. Include native skill links and a warning for custom memory locations. [#58](https://github.com/nikazzio/engramma-cli/issues/58)
- [x] Confirm both workstations use Rust and sync in both directions. Retire the one-time Bash migration and restore options. Keep the Bash snapshot and beta.6 package available for recovery. [#29](https://github.com/nikazzio/engramma-cli/issues/29)
- [x] Confirm Ubuntu 22.04 installs the exact x86-64 package built on Ubuntu 24.04, completes setup and syncs a test workspace in CI. Keep full x86-64 acceptance on 24.04 and native ARM64 checks. [#71](https://github.com/nikazzio/engramma-cli/issues/71)

### Beta.10 — Product scope and a consistent terminal experience

Beta.10, in [#83](https://github.com/nikazzio/engramma-cli/pull/83) and [#87](https://github.com/nikazzio/engramma-cli/pull/87), puts daily tasks in the terminal app and keeps the direct CLI available for people, scripts and agents.

- [x] Preview and confirm a sync for one repository, one workspace or the workspaces already on the computer. Ask for confirmation again when the archive changes the selected repositories or their destinations.
- [x] Review archive changes and retry delivery of an existing commit. Open a run by ID and read structured sync plans and results from the CLI.
- [x] Add archive search and notes, offline help, effective settings, and previews for theme and icon preferences. [#60](https://github.com/nikazzio/engramma-cli/issues/60) · [#75](https://github.com/nikazzio/engramma-cli/issues/75)
- [x] Verify the core workflows with isolated archives, local Git remotes, and a narrow terminal. Document the app, CLI and setup with recorded examples.
- [x] Share typed local diagnostics across dashboard, workspaces and repositories. Open immediately, scan in the background and support manual local refresh. Keep remote freshness explicit and never fetch or write on startup. [#85](https://github.com/nikazzio/engramma-cli/issues/85)
- [x] Keep a collapsible workspace and repository tree visible beside contextual details and actions. Expand the current checkout on startup, preserve multiple open branches and make the workspace itself target all its repositories. [#60](https://github.com/nikazzio/engramma-cli/issues/60)
- [x] Reject changes to reviewed file contents before committing or pushing, even when Git status shows the same paths. Preserve newer edits and offer a fresh review. [#84](https://github.com/nikazzio/engramma-cli/issues/84)
- [x] Align the direct Check and Sync menus with the dashboard. List targets directly and distinguish previews, executable actions and manual steps. [#60](https://github.com/nikazzio/engramma-cli/issues/60)
- [x] Show the archive location, its remote, and local, outgoing and incoming changes in one header and one review with side-by-side differences. Refresh the remote state on request and explain diverged histories. [#86](https://github.com/nikazzio/engramma-cli/issues/86)
- [x] Skip a checkout with an unexpected address without stopping the rest of a sync. Explain each finding and correct the address with `eng repair`. Receive the archive alone with `eng receive`. Cover every app action with an equivalent command and a parity test. [#60](https://github.com/nikazzio/engramma-cli/issues/60)
- [x] Compare the archive and every repository with their remotes in `eng check`, and keep `eng` and `--local` for a quick look. Show an up-to-date sync plan and ask before applying it, with `--yes` for agents and scripts. [#60](https://github.com/nikazzio/engramma-cli/issues/60)
- [x] Give every command the same rules: a plan and a question for `sync`, `setup` and `detach`, `--dry-run` for single changes and JSON for agents. Merge the wizard into `eng setup`, rename `eng resolve` to `eng conflicts`, and sync this computer and choose between file versions in the app. [#60](https://github.com/nikazzio/engramma-cli/issues/60)
- [x] Choose the value of a setting beside it, for every setting with a fixed list of values. [#75](https://github.com/nikazzio/engramma-cli/issues/75)
- [x] Refresh the terminal recordings after the interaction review. [#60](https://github.com/nikazzio/engramma-cli/issues/60)
- [x] Install the programs of mise as the last step of a sync, report the missing ones in `eng check` and in the app, and replace `eng tools` with the `tools` target. Report programs outside mise with their command. [#86](https://github.com/nikazzio/engramma-cli/issues/86)
- [x] Review the daily workflows with a user on sample data. Verify dashboard navigation, startup inside a checkout, scoped actions and return from a preview at 55×12 with color disabled. [#60](https://github.com/nikazzio/engramma-cli/issues/60)
- [x] Verify Code Review Graph startup in Codex from a repository with an untrusted mise configuration. Repair shim-based registrations while preserving user settings and report startup failures in `eng check`. [#82](https://github.com/nikazzio/engramma-cli/issues/82)

#### Incremental refactoring

Track the [code review](design/code-review-beta10.md) in [#85](https://github.com/nikazzio/engramma-cli/issues/85). The changes preserve CLI and JSON contracts, archive locks, selection checks and cancellation.

- [x] Separate Sync execution from result presentation.
- [x] Separate Check diagnostics and action eligibility from report rendering.
- [x] Identify report sections with types instead of their names, such as the archive and computer sections of a check.
- [x] Move the remaining pickers, such as search scope and note target, to the shared screen structure.
- [x] Cover the extracted code with Rust tests, and verify that changing a label leaves the behavior intact.

### Beta.11 — TOML, settings and dashboard

Beta.11, in [#89](https://github.com/nikazzio/engramma-cli/pull/89), [#90](https://github.com/nikazzio/engramma-cli/pull/90) and [#91](https://github.com/nikazzio/engramma-cli/pull/91), gives sync one meaning, describes the archive in TOML and completes the terminal app.

- [x] Make `eng sync` without a name cover everything, the shared files and every workspace on this computer, with one plan and one confirmation. The shared files are saved and sent like a workspace. The target and the archive folder are called `shared`.
- [x] Make every command do what its name says. Only `--yes` applies a plan without a question. `eng check` recommends the sync that solves a finding. `session_start` accepts `off`, `check` and `update`.
- [x] Declare a format version in the archive. A release that does not know the version leaves the archive as it is and asks for `eng update`, also in the session-start hook.
- [x] Simplify the setup wizard, with cancellation, partial failure and retry covered by tests. [#85](https://github.com/nikazzio/engramma-cli/issues/85)
- [x] Reorganize detach and uninstall, with the same coverage. [#85](https://github.com/nikazzio/engramma-cli/issues/85)
- [x] Describe the archive in `engramma.toml` and each workspace in `workspace.toml`. Define shared settings and workstation override precedence. [#39](https://github.com/nikazzio/engramma-cli/issues/39) · [#43](https://github.com/nikazzio/engramma-cli/issues/43)
- [x] Report invalid settings and unknown keys of both files in `eng check`, with their line.
- [x] Convert the existing archive once, with a preview and a backup.
- [x] Edit free values, such as numbers and paths, in the Settings screen with a cursor that moves inside the text. Show the source of each TOML setting there and in `eng config`. [#75](https://github.com/nikazzio/engramma-cli/issues/75)
- [x] Show recent runs, summary statistics and attention counts with freshness labels using local data. [#86](https://github.com/nikazzio/engramma-cli/issues/86)
- [x] Add workspaces and repositories and update Engramma from the terminal app. [#86](https://github.com/nikazzio/engramma-cli/issues/86)
- [x] Add a searchable command palette that preserves scope and confirmations. [#86](https://github.com/nikazzio/engramma-cli/issues/86)
- [x] Prepare the context panel for an optional companion while keeping targets, warnings and controls visible. Leave Tamagotchi behavior and animation for later. [#76](https://github.com/nikazzio/engramma-cli/issues/76)

### Beta.12 — Readable syncs, cross-workspace context and memory

- [x] Ask once about the finished branches of every repository, at the end of a sync, with the same list and the same effect in the shell and in the app.
- [x] Start the plan and the results of a sync with a short summary: totals by action, branch switches, skipped repositories and problems. Open the details on request, with the same content in the shell and in the app. `-v`, scripts and agents keep the complete text.
- [x] Save every changed part of the archive with one `eng save`, also from the app.
- [x] Tell every active agent where the archive is on this computer and to search it before asking about an unknown project. Write the rule in the personal instructions of each agent. [#39](https://github.com/nikazzio/engramma-cli/issues/39)
- [x] Report in `eng check` the memories that their `MEMORY.md` does not list. [#54](https://github.com/nikazzio/engramma-cli/issues/54)
- [x] Add a skill to the agent plugin that reviews the memories of one workspace on request, reports duplicates, contradictions and outdated entries with their files, and proposes corrections for the user to approve. [#54](https://github.com/nikazzio/engramma-cli/issues/54)
