+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `git_text` in the main-red check has a time limit

## Question

Filed from the leftovers of [t68](t68-pass-reads-have-a-deadline.md)'s session
(run `run-66372f58579c5-1651a`). `git_text` in
`crates/relais/src/cli/programme/drive/main_red.rs` runs `git grep` and
`git show` with no time limit, so a stuck git there stalls the drive. Bound it;
a timeout must not be read as "no repair ticket" (that would file a duplicate
repair ticket), but as a failed check that is retried next round.

## Look at

- `crates/relais/src/cli/programme/drive/main_red.rs`: `git_text` and its
  callers.
- The bounded git helper the pass's other reads use (t51, t68).

## Answer looks like

A merged change, with a test using a fake git that hangs, asserting that the
call ends within its wall and that the caller reports an error rather than
"no repair ticket".

## Handoff
