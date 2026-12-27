+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The API gate's new modules have no feature entry

## Question


PR #1519 (loyal-gem, the tick waits for the API) added `crates/greenlift-core/src/backoff.rs` and changed `crates/greenlift-core/src/lib.rs` and `crates/greenlift-ledger/src/successor.rs`. No feature entry covers them: the reviewers flagged this as drift (advisory), and the session left it unfixed. Give them a feature entry, either a new one or an existing one that owns them, so the drift check is clean.

## Look at
- `crates/greenlift-core/src/backoff.rs`, `crates/greenlift-core/src/lib.rs`, `crates/greenlift-ledger/src/successor.rs`.
- `features/` and the plan `docs/plans/2026-12-27-tick-waits-for-api.md`.

## Answer looks like
- The three files are named by a feature entry, and the feature drift check reports none of them.
