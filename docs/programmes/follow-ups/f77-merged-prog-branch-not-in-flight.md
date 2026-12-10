+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A merged `prog/` branch does not hold its ticket in flight

## Question

`relais programme frontier` treats an open ticket as in flight while a
`prog/<slug>/<id>` branch exists, locally or on origin
(`crates/relais/src/programme/load.rs:519-520`; the listing filter is
`crates/relais/src/cli/programme.rs:317-320`).
A branch whose work already merged keeps the ticket off the frontier
forever. f28 sat 15 days this way: its branch only filed the ticket
(#587, merged 2026-11-25 by a different sha, so `--is-ancestor` fails),
and the 2026-12-10 drive skipped it unseen; the branch was deleted by hand
that day.

What should the frontier do with a `prog/` branch whose PR is merged (or
whose diff against origin/main is empty) while its ticket is still open:
list the ticket as ready, or list it with the branch named as stale?

## Look at

- `crates/relais/src/programme/load.rs` around 519, and how `in_flight`
  reaches `frontier`, `launch` and `next` (`crates/relais/src/cli/programme.rs:317`;
  covered by `tests/it/programme_cli.rs:317`).
- How the branch's merge can be told without the network: an empty
  `git diff origin/main...<branch>` over the ticket's paths, or the
  branch tip's patch-id present on main; `gh` only as a fallback.
- The driver's step 5 in the programme skill ("an open ticket with a
  `prog/` branch … no merged PR is listed as held").

## Answer looks like

A change with a test: an open ticket whose `prog/` branch carries no diff
against origin/main reads as ready (or is named stale in the JSON row), and
a branch with unmerged work still holds it in flight.
