+++
type = "task"
mode = "afk"
status = "open"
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
