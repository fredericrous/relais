+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the FailsToLaunch fake's cut is a plain bool

## Question

In dizzy-dome's test fake (greenlift PR #1781, `drive.rs`), `FailsToLaunch::cut`
is a `Cell<bool>` but is never set after construction, so it can be a plain
`bool`. This was the lang:rust code reviewer's optional low finding, left
unfixed because changing the tree would have restarted every review.

## Look at

- `FailsToLaunch` in the `drive.rs` tests and its uses.

## Answer looks like

`cut` is a `bool`; the drive tests, clippy and fmt pass unchanged.

## Resolution

gist: `FailsToLaunch::cut` in the drive tests is a plain `bool`; test-only.

`FailsToLaunch::cut` (`crates/greenlift/src/cli/programme/drive.rs`) is set only
by the two constructors and read only in `launched`, so it is a `bool`. The
drive tests (333 passed before and after), clippy on test targets and fmt pass.
Plan: `docs/plans/2026-12-31-failstolaunch-cut-plain-bool.md`.
