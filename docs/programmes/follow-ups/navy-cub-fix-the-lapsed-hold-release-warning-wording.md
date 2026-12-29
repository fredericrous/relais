+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Fix the lapsed-hold release warning wording

## Question

When a release cannot give a hold back, the warning in
`crates/greenlift/src/cli/programme/hold.rs` says the hold "ends by itself".
Since PR #1634 a peer can take over a lease that has already lapsed straight
away, so for a lapsed hold that wording is wrong. What should the warning say
for a hold that is still live and for one that has already lapsed?

## Look at

- The release warning text in `crates/greenlift/src/cli/programme/hold.rs`.
- The takeover rules from PR #1634 and the release fix in PR #1643.

## Answer looks like

A merged PR whose warning matches what happens to the hold, with a test that
checks the lapsed case's text.

Filed by the fold of quirky-button (PR #1643), from its session's leftovers.
Low priority.
