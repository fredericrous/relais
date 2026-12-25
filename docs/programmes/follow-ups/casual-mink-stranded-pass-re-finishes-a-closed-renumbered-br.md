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
because its ticket was renumbered onto the base, so the tick stops sending
a `finish` event for it?

On 2026-12-25 the follow-ups tick sent `finish` for
`prog/follow-ups/f174-relais-patch-weakened-test` (head `7c8e931f82`,
PR #1029), giving the reason "its ticket is still open". But PR #1029 was
closed on 2026-12-18 with the comment "superseded by #1192". #1192 is
merged and files that ticket on main as `f230-relais-patch-weakened-test.md`.
On main, `f174` is now a different ticket (`f174-hitl-grilling-decided-by-agent`).

Why this happens, in `crates/greenlift-programme/src/programme/stranded`:

- `probe.rs` `ticket()` reads `docs/programmes/<slug>/<id>.md` at the
  branch head before it reads the base. At the head, the branch's own copy
  of the file exists and says `status = "open"`. The base has no such file
  because it was renamed to f230. So `ticket_open` is `Some(true)`, read
  from a file that only the closed PR adds.
- In `stranded.rs` `table()`, the `TicketOpen` row comes before the
  `closed` row. A closed-unmerged PR with no open PR beside it is
  therefore classed `TicketOpen` (it acts, and sends `finish`), never
  `ClosedUnmerged` (which only reports).

Each tick then spends a model run that finds the PR already closed with
a comment. The same could happen to every branch renumbered by #1186 and
#1192.

Candidates: read "is the ticket open" from the base only, and treat a file
that exists only on the head as not open; or check `closed` before
`TicketOpen` when the ticket file is absent at the base. The acceptance:
a probe test where the head adds an open ticket, the base lacks it, and
the PR is closed unmerged, classifies as `ClosedUnmerged`.
