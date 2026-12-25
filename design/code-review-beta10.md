# Beta.10 maintainability review

Scope — local Rust tree, with a closer reading of dashboard navigation, Check, Sync, archive review and delivery. This is a targeted source review. It does not cover every command or platform.

## Archive review guarantees

- **Delivery target consistency.** Archive review compared HEAD and upstream when retrying a push. A changed push URL could redirect the reviewed commits. Review now captures the existing push fingerprint and Save passes it to the final delivery check. A regression test changes only the push URL and verifies that neither bare repository advances. Keep the explicit CLI push-only operation separate from a recorded retry.
- **Review granularity.** The review records the exact contents of the area. A save compares them under the archive lock, and compares the commit again before the push. Newer edits stay local.

## Changes since `3afa283`

- **Check.** Argument parsing, inspection, action selection and reporting live in `src/check/`. The coordinator retains the interactive loop. `AuditScope` distinguishes a workspace named `archive` from the archive itself. Diagnostic disclosure rules keep private installation instructions out of JSON runs, including their standard error.
- **Sync.** The coordinator keeps the archive lock, validates the selection again after receiving changes and releases the lock before presenting results. Preflight, workspace batches, checkout work, delivery, and the plan or results after the lock is released have separate modules. Preview and application share the same session settings.
- **Terminal.** Shared frame drawing lives in `src/picker/frame.rs`. Archive review rendering lives in `src/review/screen.rs`. The inspection menu had no callers supplying actions, so its unused confirmation path was removed. Plan approval and finding actions retain their own confirmations.
- **Findings.** `Status` types the severity of every finding. JSON and logs keep the same spelling. The shell and app reports of a check share one screen.
- **Choices.** `src/picker/choose.rs` handles every list to pick from, with the rows, filter and keys of the other screens. Notes and branch cleanup confirm through the shared plan screen.
- **CLI.** Dispatch and offline help match the same command enum. The inventory also reserves command names and the historical `resolve` alias when creating a workspace.

## Remaining work

Planned for beta.11 in a separate pull request: simplify the setup wizard (`guide` and `choose_source`) and reorganize detach and uninstall (`detach` and `profile_transition`). Both write or remove local files, so cover cancellation, partial failure and retry before moving code.
