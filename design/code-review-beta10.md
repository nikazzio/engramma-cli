# Beta.10 maintainability review

Scope — local Rust tree, with a closer reading of dashboard navigation, Check, Sync, archive review and delivery. This is a targeted source review. It does not cover every command or platform.

## Archive review guarantees

- **Delivery target consistency.** Archive review compared HEAD and upstream when retrying a push. A changed push URL could redirect the reviewed commits. Review now captures the existing push fingerprint and Save passes it to the final delivery check. A regression test changes only the push URL and verifies that neither bare repository advances. Keep the explicit CLI push-only operation separate from a recorded retry.
- **Review granularity.** The review records the exact contents of the area. A save compares them under the archive lock, and compares the commit again before the push. Newer edits stay local.

## Changes since `3afa283`

- **Check.** Argument parsing, inspection, action selection and reporting live in `src/check/`. The coordinator retains the interactive loop. `AuditScope` distinguishes a workspace named `archive` from the archive itself. Diagnostic disclosure rules keep private installation instructions out of JSON runs, including their standard error.
- **Sync.** The coordinator keeps the archive lock, validates the selection again after receiving changes and releases the lock before presenting results. Preflight, workspace inspection, checkout work, delivery and output have separate modules. Preview and application share the same session settings.
- **Terminal.** Shared frame drawing lives in `src/picker/frame.rs`. Archive review rendering lives in `src/review/screen.rs`. The inspection menu had no callers supplying actions, so its unused confirmation path was removed. Plan approval and finding actions retain their own confirmations.
- **CLI.** Dispatch and offline help match the same command enum. The inventory also reserves command names and the historical `resolve` alias when creating a workspace.

## Remaining work

1. Extract the remaining preview and completion branches in `Session::sync` one at a time. Exercise cancellation, rejected pushes and changed destinations after each extraction. Keep the lock lifetime visible in the coordinator.
2. Replace internal string comparisons for finding severity with a typed value. Preserve the existing JSON spelling and exit codes with fixture tests.
3. Move the remaining `menu_with_state` callers to shared list controls after covering multi-selection, scrolling, cancellation and terminal restoration. Keep the setup wizard and detach workflow in separate changes.
