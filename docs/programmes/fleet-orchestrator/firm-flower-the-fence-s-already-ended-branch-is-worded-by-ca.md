+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the fence's already-ended branch is worded by cause with a cli row and a drive test

## Question

From jade-grouse (greenlift PR #1634): the fence's "had already ended" branch in `drive/fleet.rs` (around line 905) also matches the "not ours" case. Word it by cause, add its row to `docs/cli.md`, and add a drive test for that branch.

## Look at

- jade-grouse's Resolution and plan `docs/plans/2026-12-29-lapsed-lease-takeover.md`.

## Answer looks like

The change lands with a test or check that fails without it.

## Resolution

gist: a fence whose SIGTERM cannot be delivered names its cause: a gone process `had already ended`, one this user may not signal `was not stopped; permission denied for pid <pid>`.

The match in `Pass::fence` names all three causes, so a fourth does not compile
without a line. After a permission denial the `next:` line gives the `ps`
command that shows whose process it is. Both lines have their row in
`docs/cli.md`. The drive test `a_signal_that_fails_is_worded_by_its_cause`
fails with the old wording put back, and
`a_denied_signal_with_no_node_known_names_the_holders_command` covers a row
that names no node. The marker is kept or dropped as before.
Plan: `docs/plans/2026-12-30-fence-line-by-cause.md`.
