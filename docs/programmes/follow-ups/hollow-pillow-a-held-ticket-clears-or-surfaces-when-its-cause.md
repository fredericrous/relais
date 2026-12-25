+++
type = "task"
mode = "afk"
status = "open"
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
2. **A hold that grows old reaches the person.** A `held:` line (free text, or
   a named cause still open) older than a threshold, above all on a ticket
   whose branch carries finished, unmerged work, is paged once (inbox line or
   notification), not only printed truncated in `frontier`
   ("t02 … held (handoff): …"). A hold that waits on the person (a trust, a
   grilling) says so and is paged at once.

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
edit to the held ticket, and a `held:` older than the threshold produces one
page naming the ticket and its reason; tests cover both. The stranded-work
question is answered with a test (cross-repository branch found) or a recorded
reason.
