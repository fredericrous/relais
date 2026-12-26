+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# stranded pass re-finishes a closed renumbered branch

## Question

How should the stranded pass treat a branch whose PR was closed unmerged
because its ticket was filed on the base under a new id? Today the tick
sends a `finish` event for it, and it should not.

On 2026-12-25 the follow-ups tick sent `finish` for
`prog/follow-ups/f174-relais-patch-weakened-test` (head `7c8e931f82`,
PR #1029), giving the reason "its ticket is still open". But PR #1029 was
closed on 2026-12-18 with the comment "superseded by #1192". #1192 is
merged and files that ticket on main as `f230-relais-patch-weakened-test.md`.
On main, `f174` is now a different ticket (`f174-hitl-grilling-decided-by-agent`).

Each such branch head then costs one `finish` run, and that run only finds
the PR already closed. The same could happen to every branch that #1186
and #1192 refiled.

A second case has the same cause. On 2026-12-26 the skills follow-ups tick
sent `finish` for
`prog/follow-ups/loyal-acorn-which-stale-window-the-board-used-for-a-claim-at`
(head `00704f081`, no PR), with the same reason. The ticket had been closed on
main on 2026-12-23 by skills PR #157, from another branch
(`docs/close-loyal-acorn`), which landed this branch's findings with a reworded
opening. The head's older copy still says `status = "open"`, so the run found
nothing to do.

## Look at

In `crates/greenlift-programme/src/programme/stranded`:

- `probe.rs` `ticket()` takes the status of `docs/programmes/<slug>/<id>.md`
  from the branch head's copy, and from the base's only when the head has
  no such file (the base is always read too, for `held:` reasons). At
  the head, the branch's own copy of the file exists and says
  `status = "open"`. The base has no file at that path, because the ticket
  was filed there as f230. So `ticket_open` is `Some(true)`, read from a
  file that only the closed PR adds.
- In `stranded.rs` `table()`, the `TicketOpen` row comes before the
  `closed` row. So a PR that was closed unmerged, with no open PR beside
  it, is classed `TicketOpen` (it needs a session, which sends `finish`)
  and never `ClosedUnmerged` (which only reports).
- The row order comes from `docs/plans/2026-12-24-tick-finishes-stranded-work.md`.
  A fix that reorders the rows amends that plan's table.

## Answer looks like

Keep reading the ticket at the head first: a branch that closes its own
ticket has it closed at the head and still open on the base, so reading
the base alone would break merges. Instead, when the PR is closed unmerged
and the ticket file exists only at the head, do not count the ticket as
open. That branch then reaches `ClosedUnmerged`.

Acceptance: a probe test where the head adds an open ticket, the base
lacks it, and the PR is closed unmerged, classifies as `ClosedUnmerged`.
A branch whose open ticket is on the base still classes `TicketOpen`.

For the second case: a ticket open at the head but closed on the base is not
open. Such a branch with no PR must not fall through to `NoPr`, which would
open a PR for work the base has already replaced. It is only reported. Its
probe test has the ticket open at the head, closed on the base, and no PR.
