+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# the drive's list still stops at the origin ceiling's hung checkouts

## Question

Filed from the Resolution of [chalky-cactus](chalky-cactus-the-drive-s-repository-list-reaches-checkouts-be.md) (closed, greenlift PR #1741): origin reads now have their own ceiling of 64, so a healthy unlisted checkout after fewer hung ones is listed. But as many hung checkouts as the ceiling still spend the 30 s wall, and the checkouts after them are not listed on that pass. Should the drive reach them on the same pass, by reordering the unlisted checkouts first, by a higher ceiling, or by a per-read timeout that frees the wall sooner?

## Look at

- `crates/greenlift/src/cli/programme/drive.rs`: `Cloner::sync` and `Repos::refresh`.
- `crates/greenlift-programme/src/programme/load/origins.rs`: the origin gate, its ceiling and wall.
- The test `a_drive_asks_each_hung_plain_checkout_once` and the test added by PR #1741.

## Answer looks like

A merged change with a test: at least ceiling-many hung plain checkouts sorting first, plus a healthy unlisted checkout after them, and one drive pass lists the healthy one; or a recorded decision that the limit stays, with its reason.

## Resolution

gist: the limit stays: a list that stops after a full ceiling of hung checkouts (64 at most) is accepted, and no code changes.
decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/epic-star-the-drive-s-list-still-stops-at-the-origin-ceili.md.

Why the limit stays:

- It is far from what is seen. On 2026-12-31 the root the tick drives here held 77 plain
  checkouts. `git remote get-url origin`, run in each one after another, took 1.6 s in all
  at a load of 14, and none hung. With the full ceiling, 64 of the 77 would have to hang
  at once. Where the open-file limit is 256 the ceiling is at most 28, still 28 hung at once.
- Missing the list costs little. The drive finds checkouts and their maps on disk, not in
  `repos.json`, and a removal writes its own entry with the origin. Until a later pass
  lists it, an unlisted checkout is missing from `programme repos`, `repos clone` cannot
  bring it back if it is deleted by hand, and the watch may read `no claim` for a ticket in it.
- It is not silent. The drive prints `origin reads stopped at their 30 s wall`, with the
  checkouts that timed out and those not read. Each pass asks again, and the checkout is
  listed once fewer than the ceiling hang.

Why not each option:

- **Unlisted checkouts first**: an unlisted hung checkout never answers, so it stays
  unlisted and keeps sorting first. The order helps only when the hung ones were listed before.
- **A higher ceiling**: it moves the number and keeps the limit. The open-file limit
  bounds it, and each read is a git process and a thread.
- **A shorter limit per read**: a slow but healthy checkout would be timed out, and a name
  that needs its origin then fails closed. That trades a rare gap in a list for tickets
  that do not start.

Reopen it when a drive's `origin reads stopped` line shows a `not read` group while the
timed-out checkouts fill the ceiling. The next step is then the one the `holds-until` note
on `ORIGIN_CEILING` (`crates/greenlift-programme/src/programme/gitgate.rs`) names:
remember across passes which checkouts hung.

Not checked: past `origin reads stopped` lines. The tick prints them in its pane and
no log keeps them, so the first point rests on the measure above and not on a history.
