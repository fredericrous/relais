+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Three drive functions are over the 100-line limit

## Question

Filed from t43's final report (`fleet-orchestrator`, 2026-12-12, PR #916). The disk-full handling added to `cli/programme/drive.rs` left three functions over 100 lines, and `greenspotter-size` now warns on them. The gate is set to warn, so the commit and push went through. Should those three functions be cut below 100 lines now, with the behaviour unchanged, as f95 asks for two verify functions?

## Look at

- `crates/relais/src/cli/programme/drive.rs`: run `greenspotter-size` on it to get the three names and their lengths.
- [f95](f95-verify-long-functions-under-100-lines.md): the same signal on other files, and its waiver pattern.
- ADR-0089 (`code.size-signals`), through `greentopo resolve`, for what the 100-line signal is.

## Answer looks like

Each named function cut below 100 lines, with the behaviour unchanged and the drive tests passing; or a Resolution that says why each stays over and carries a `holds-until` waiver, as f95's does.

## Resolution

Yes, cut by pure extraction in `cli/programme/drive.rs`; the three functions were `pass` (108 non-blank lines), `start_run` (119) and `drive_with` (107). Now `pass` is 95, `start_run` 93 and `drive_with` 87. Helpers: `skip_reason` (the status, paused and working-tree skips, called in the same order before the lock), `next_attempt` (the attempt and network-retry counters, with a `RetryCost` instead of a bool), `start_failed` (the failed-spawn restore and warning) and `finish` (the closing print, interrupt notice and failed summary). Order of effects and messages unchanged. Plan: `docs/plans/2026-12-12-drive-functions-under-100-lines.md`.

gist: `pass`, `start_run` and `drive_with` in drive.rs cut under 100 lines by extracting `skip_reason`, `next_attempt`, `start_failed` and `finish`; no behaviour change.
