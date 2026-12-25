# Beta.10 maintainability review

Scope — local Rust tree, with a closer reading of dashboard navigation, Check, Sync, archive review and delivery. This is a targeted source review. It does not cover every command or platform.

## Before release

- **Delivery target consistency (fixed locally).** Archive review compared HEAD and upstream when retrying a push. A changed push URL could redirect the reviewed commits. Review now captures the existing push fingerprint and Save passes it to the final delivery check. A regression test changes only the push URL and verifies that neither bare repository advances. Keep the explicit CLI push-only operation separate from a recorded retry.
- **Review granularity (fixed).** The review records the exact contents of the area. A save compares them under the archive lock, and compares the commit again before the push. Newer edits stay local.

## Recommended sequence

1. **Separate Sync output from execution.** In `src/project_sync.rs`, `sync` spans roughly 830 lines across archive receipt, checkout operations, delivery and reporting. Start with a typed outcome shared by the report, JSON and log. Keep the archive lock and post-receive selection validation in the orchestrator. Test cancellation, changed destinations and partial delivery after each extraction.
2. **Give Check ownership of its actions.** In `src/check.rs`, `run_once` spans roughly 640 lines. Collection depends on `CheckAction` in `src/report/summary.rs`. Move the enum beside the check result. Test action eligibility independently of terminal input, including stale retries and absent workspaces.
3. **Share target data before adding menus.** The dashboard, Check and Sync share one tree with typed states and actions. Check still recognizes the archive and computer sections by name in `src/report/summary.rs`. Give the sections a type.
4. **Extract shared list behavior.** `src/picker/frame.rs` holds the focus, scrolling and command bar of the main screens. Move the remaining users of `src/picker.rs::menu_with_state` to it. Reserve the side panel for rendering context supplied by the active screen, including future statistics or an optional companion.

## Keep

Preserve the terminal restoration guard, centralized style roles, checkout validation and storage snapshots. Rust modules, structs and enums already suit these responsibilities. Keep the focused Bats scenarios as end-to-end checks and extract one boundary per change. A directory-wide rename would make the release diff harder to verify.
