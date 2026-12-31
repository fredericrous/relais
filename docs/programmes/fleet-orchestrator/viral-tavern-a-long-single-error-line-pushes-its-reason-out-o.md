+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a long single error line pushes its reason out of the fence's 160-character cut

## Question

Left by [rapid-walrus](rapid-walrus-lease-fence-keeps-every-line-of-a-multi-line-err.md)
(greenlift PR #1776, merged as 1ac4ce4b69). The lease-fence hook in
`claude-plugin/hooks/lease-fence.ts` now joins the command's own line with the
lines after it, then applies the 160-character cut. When a single error line is
long, a second line can push the first line's reason out of that cut. The
backend code reviewer raised this; the session left it as is on purpose,
because the command always runs from a ticket worktree.

Decide whether the cut must keep the reason for a long single line (for
example, cut from the front of the joined text, so the tail survives), and if
it must, change the fence and add a test with a long single error line that
shows the reason at the 80-column wrap. If the cut stays, record that in the
Resolution with the worktree reason.

## Look at

- `claude-plugin/hooks/lease-fence.ts` and its test.
- `docs/plans/2026-12-31-lease-fence-keeps-every-line.md` (the review finding).
- The Resolution of [even-bee](even-bee-the-lease-fence-line-keeps-the-failure-reason-an.md).

## Answer looks like

A test with a long single error line, which keeps the reason within the 80
columns and passes, and the fence line still keeps the reason; or a Resolution
that states the cut stays and why.

## Resolution

gist: a long `lease not checked` line keeps git's reason, since the fence writes the session's own directory as `<cwd>` before the cut.

decided-by: agent (ADR-0080). The cut had to keep the reason: run with this ticket's own worktree
path, git's dubious-ownership error lost `detected dubious ownership`, even as a single line, so
the worktree path was no reason to leave it. The 160-character cut is unchanged; only a cause over
it has the directory rewritten, and a `safe.directory` command keeps its path. Cutting from the
front would have lost the reason of a long ssh failure. Plan:
[lease-fence shortens its directory](../../plans/2026-12-31-lease-fence-shortens-its-own-directory.md).
