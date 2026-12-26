+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A released ticket whose branch another session works gets the wrong dry-run reason

## Question

`drive --dry-run` explains a released ticket it will not start
(`cli/programme/drive/read.rs`, end of `read_frontier`). A ticket that is not
in `ready`, `running` or `evented` prints `released <id>: not startable`,
then "blocked, closed, or held in its Handoff". A released ticket whose
`prog/<slug>/<id>` branch a live session of *another* map's drive works
(a stranded-work "finish" run, say) also lands there. `frontier` drops it
because a branch works it, `read_stranded` skips it because it is not parked,
and this map's `launches` does not list the other drive's run, so it is not
`running`. The dry run then names a cause that does not hold. Should the dry
run name the session on the branch, for example `released <id>: its branch
is worked by <session>; starts once that ends`, instead?

Seen on 2026-12-25 on decisions rnd-ci-rollout t02. At about 22:10 UTC,
after `rearm --held --ticket t02-templates-carry-mode-job`, the dry run
printed nothing at all for t02: only t07's start and "host full (5 of 5)".
That run used relais before v0.125.0. Meanwhile greengate follow-ups' finish
run `f4858472` (21:41 to 22:21 UTC) was on t02's branch and opened
greengate#884. The tick started t02 at 22:41 UTC once a place was free, so
the launch itself was right. Only the explanation was missing, and it read
as a stuck ticket. The `not startable` wording above was found by reading
v0.125.0's code; it has not been observed in a pass.

## Look at

- `crates/relais/src/cli/programme/drive/read.rs`: `read_frontier` (the
  `stuck` dry-run lines) and `read_stranded` (the `parked` heads).
- `relais programme frontier`: "that no `prog/<slug>/<id>` branch works".
- f280 (`rearm --held`) and blond-plaza (released tickets and `due`).

## Answer looks like

A drive test: a released ticket whose branch has a live worker that is not
this map's launch. The dry run names that worker and does not say "blocked,
closed, or held in its Handoff". The next pass with no worker on the branch
and a free place starts the ticket.
