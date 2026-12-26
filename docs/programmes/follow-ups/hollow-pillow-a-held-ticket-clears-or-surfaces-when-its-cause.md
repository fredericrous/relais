+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-25"
+++
# A held ticket clears or surfaces when its cause goes

## Question

A `held:` line under a ticket's `## Handoff` is free text, and it holds until
a person or session deletes it (`parse.rs` `handoff_held`; the stranded-work
pass classes the ticket's branch `Held(HandoffHeld)` and leaves it alone).
Nothing re-reads its cause, and nothing says it has grown old.

What it cost (found 2026-12-25): decisions `rnd-ci-rollout` t02 was held on
2026-12-17 with "relaunch refused by tooling … (relais follow-up f210)". Its
work was finished and pushed (greengate
`prog/rnd-ci-rollout/t02-templates-carry-mode-job`, `e18fe0a`) with no PR. f210
closed, the hold stayed, and for 8 days every rnd repository without the `mode`
job, relais among them, was judged on every check, while t03 to t08 waited
behind t02. t07 was held the same way on a person's step (`greengate trust`)
that nothing ever paged. Both holds were lifted by hand on 2026-12-25 (decisions
#1169, #1171).

Two gaps, one ticket:

1. **A hold that names its cause clears by itself.** For example
   `held_on = ["relais:follow-ups/f210"]` (a ticket in any repository under the
   root), which stops holding once that ticket is `closed`. That is the
   cross-repository case of [docile-stork](docile-stork-blocked-by-waits-on-an-outside-release.md)'s
   `waits_on` (a GitHub release): decide whether it is one more condition kind
   there (`ticket:<repo>:<slug>/<id>`) or a field of its own. A free-text
   `held:` stays for causes that cannot be named.
2. **Every hold expires into a review.** Each hold, free-text `held:` or a
   named `held_on`, carries a review-by date (for example
   `held_until = "YYYY-MM-DD"`), with a default (about 7 days from the hold's
   commit) when none is written, since a named cause can be abandoned and
   never close. Past that date the hold does not silently release: the
   ticket is paged once (inbox line or notification), and the drive shows it as
   waiting on a decision (renew the date, lift the hold, or close), not only
   printed truncated in `frontier` ("t02 … held (handoff): …"). The page says
   whether the ticket's branch carries finished, unmerged work. A hold that
   waits on the person (a trust, a grilling) says so and is paged at once.
   Decide the default, where the date is written (frontmatter or the `held:`
   line), and what `relais programme check` refuses (a date in the past on a
   new hold, a missing date once the default is gone).

Also answer: does the stranded-work pass read a ticket's branch in the
repositories its `repos` names, or only in the map's own repository? t02's map
is in decisions and its branch in greengate. If only the map's repository is
read, cross-repository tickets are invisible to it even without a hold: fix it
or record why not.

## Look at

- `crates/greenlift-programme/src/programme/parse.rs` (`handoff_held`),
  `analysis.rs` (`Standing::Held`), `stranded.rs` (`held`, `HoldReason`),
  `load/branches.rs` (which repository's `origin/prog/<slug>/<id>` is read).
- docile-stork, the outside-wait ticket this one shares a mechanism with.
- decisions `docs/programmes/rnd-ci-rollout/` t02 and t07, before #1169 and
  #1171, for the two holds that rotted.

## Answer looks like

A merged relais PR in which a ticket held on a named ticket of another
repository becomes ready on the drive pass after that ticket closes, with no
edit to the held ticket, and a hold past its review-by date (written or
default) produces one page naming the ticket, its reason and its branch's
unmerged work, and stands as needing a decision, not ready; tests cover
both, including a `held_on` whose named ticket never closes. The stranded-work
question is answered with a test (cross-repository branch found) or a recorded
reason.

## Resolution

gist: `held_on` names a cause ticket in any repository and clears by itself once it closes; every hold has a review-by day, after which the ticket stands needing a decision and is paged once.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/hollow-pillow-a-held-ticket-clears-or-surfaces-when-its-cause.md

Plan: `docs/plans/2026-12-26-held-ticket-clears-or-surfaces.md`.

1. **A named cause.** `held_on = ["<repo>:<slug>/<id>"]` is a field of its
   own, not a condition kind of docile-stork's `waits_on`: it needs only the
   git read a map's `pause.until` already does (`pause::ticket_closed`), while
   `waits_on` needs a cached forge read. A later `waits_on` may accept the
   same key. An unreadable cause keeps the hold and says why.
2. **Every hold is reviewed.** `held_until = "YYYY-MM-DD"` in the front
   matter, else 7 days after the commit that last changed a hold line
   (`git log -G`, as loose as the parser). From the next day the ticket
   stands `Review` ("needs a decision"): not ready, not released, counted
   held, and above an unclaimed `prog/` branch. A `held: person: …` reason
   and an unreadable date are reviewed at once. The drive appends one
   `hold_review` event per ticket and date, paged as `HOLD REVIEW` with the
   reason, each repository's unmerged branch work and the file to edit.
   `check` refuses a malformed `held_on` entry, a malformed `held_until` and
   `held_until` with no hold; it cannot tell a new hold, so it does not
   refuse a past date (which pages at once).
3. **Stranded work across repositories.** The stranded pass probes every
   repository holding a map and reads a branch's ticket in that branch's own
   repository only; the frontier reads `prog/` branches in the map's
   repository only. A ticket worked from another repository's branch (t02's
   case) is therefore not in flight. Not fixed here: which repository's
   branch wins and which worktree a relaunch resumes is a design of its own.
   A test pins the current reading, and the `hold_review` page names such a
   branch's unmerged work, which is what made t02's rot invisible.
