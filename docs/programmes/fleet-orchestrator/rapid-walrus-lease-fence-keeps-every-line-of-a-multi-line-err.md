+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# lease-fence keeps every line of a multi-line error

## Question

From even-bee's leftovers (greenlift PR #1739). When `greenlift native
lease-fence` fails with a multi-line error, the fence in
`claude-plugin/hooks/lease-fence.ts` keeps only the line that starts
`greenlift: ` and drops the rest. The command is documented to write one
line, but nobody has checked every error path. Find out whether any path in
`lease_fence.rs` / `native.rs` writes more than one line. If one does, make the
fence keep the reason (join the lines before the cut, or make the command
write one line), and add a test. If none does, add a test that pins the
one-line contract.

## Look at

- `claude-plugin/hooks/lease-fence.ts` and its test.
- The error paths of `greenlift native lease-fence` (`lease_fence.rs`, `native.rs`).
- The Resolution of [even-bee](even-bee-the-lease-fence-line-keeps-the-failure-reason-an.md).

## Answer looks like

A PR with a test that holds for a multi-line failure (or a test of the
one-line contract), and the fence line still keeps the reason.
