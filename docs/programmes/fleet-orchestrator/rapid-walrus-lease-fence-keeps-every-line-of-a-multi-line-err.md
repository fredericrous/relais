+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a multi-line `greenlift native lease-fence` error now keeps its later lines in the `lease not checked` line, since git's stderr from the repository read can span lines.

One path writes more than one line: an unreadable repository key. `shared_repo_key_at` puts git's
whole stderr into the error, and `cli::main` prints it as `greenlift: {e}`. Measured: an unknown
repository extension makes `git remote get-url origin` write `fatal: unknown repository extension
found:` then `\tbogus`, and the fence kept only the first. `exitCause` now joins the command's own
line with the lines after it, before the 160-character cut. The deny and warning lines (exits 26 to
28) are one line by construction (`unread` joins whitespace), so `lineOf` is unchanged. Tests: the
measured git stderr, the same with a long repository path, and the trailing-line case.
Plan: [lease-fence keeps every line](../../plans/2026-12-31-lease-fence-keeps-every-line.md).
