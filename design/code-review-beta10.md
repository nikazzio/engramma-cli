# Beta.10 maintainability review

Scope — local Rust tree, with a closer reading of dashboard navigation, Check, Sync, archive review and delivery. This is a targeted source review. It does not cover every command or platform.

## Before release

- **Delivery target consistency (fixed locally).** Archive review compared HEAD and upstream when retrying a push. A changed push URL could redirect the reviewed commits. Review now captures the existing push fingerprint and Save passes it to the final delivery check. A regression test changes only the push URL and verifies that neither bare repository advances. Keep the explicit CLI push-only operation separate from a recorded retry.
- **Review granularity (open).** In `src/review.rs`, `archive_changes` stores porcelain status for workspace files. The check in `src/save.rs` can miss a second edit to an already modified file with identical status. The review currently describes paths and states. If confirmation must cover exact contents, add a test that edits the same path during confirmation, then compare the staged content against a reviewed snapshot before committing. Preserve newer edits on mismatch.

## Recommended sequence

1. **Separate Sync output from execution.** In `src/project_sync.rs`, `sync` spans roughly 830 lines across archive receipt, checkout operations, delivery and reporting. Start with a typed outcome shared by the report, JSON and log. Keep the archive lock and post-receive selection validation in the orchestrator. Test cancellation, changed destinations and partial delivery after each extraction.
2. **Give Check ownership of its actions.** In `src/check.rs`, `run_once` spans roughly 640 lines. Collection depends on `CheckAction` in `src/report/summary.rs`. Move the enum beside the check result and have the report return a selected action. Test action eligibility independently of terminal input, including stale retries and absent workspaces.
3. **Share target data before adding menus.** Dashboard counts depend on English status labels in `src/app/dashboard.rs`. Use a checkout state enum with a separate display mapping. Share the read-only target catalog with the direct Check and Sync selectors. Keep validation fresh before writes. In `src/log.rs`, replace lookup by the label “Retry push” with a typed action or the index captured when adding the row. Verify that changing a label leaves behavior intact.
4. **Extract shared list behavior.** Compare `src/picker/board.rs::select` with `src/picker.rs::menu_with_state`. Share cursor, page and filter transitions with small Rust unit tests. Keep the different keyboard contracts explicit. Dashboard shortcuts and type-to-filter reports treat printable keys differently. Reserve the side panel for rendering context supplied by the active screen, including future statistics or an optional companion.

## Keep

Preserve the terminal restoration guard, centralized style roles, checkout validation and storage snapshots. Rust modules, structs and enums already suit these responsibilities. Keep the focused Bats scenarios as end-to-end checks and extract one boundary per change. A directory-wide rename would make the release diff harder to verify.
