+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-13"
+++
# Did the 41 re-armed drive events reach done?

## Question

On 2026-12-11, [t36](t36-rearm-given-up-events.md) ran `relais programme
rearm` over the 41 drive events given up during that day's ECONNREFUSED
outage: 38 re-armed at once, and 3 more (`5d08f129c8c7-follow-ups`) a minute
later. Per programme counts are in t36's Resolution. After at least two
drive passes of each programme, how many of the 41 reached done? The target
is 80% (33 of 41). The installed relais predated t36's free-run change when
they were re-armed, so an event that met another connection error could
have spent its attempts again.

## Look at

- `<state>/drive/<key>-<slug>/events.json` of the 10 programmes named in
  t36's Resolution: each event's status, `attempts` and `failed_said`.
- The watch log for `network_down` lines since 2026-12-11.
- `relais --version` of the installed binary, against the release that
  holds #862.

## Answer looks like

A count per programme of re-armed events that are done, pending, or given
up again, with the total against the 80% target. For each event given up
again, its last error. If the total is short, name the cause (a second
outage, the pre-#862 binary, a fold run that failed on its own) and file a
ticket for it.

## Resolution

gist: 38 of the 41 re-armed drive events reached done (93%, target 80%); none was given up again.

Counted on 2026-12-13 from `<state>/drive/*/events.json` and `runs/<session>.exit`.
An event counts as re-armed when it had three failed runs before the re-arm
(2026-12-11 22:15 local) and its attempts were then reset. It counts as done
when a run after the re-arm exited 0 and the event is not `failed_said`. One
more event (`dcf488b4b56c-fleet-orchestrator`, a `drained` one with attempts 3
and no give-up said) was never re-armed, which makes 41 and not 42.

| programme | re-armed | done | not run again |
|---|---|---|---|
| 0a380a6b1639-follow-ups | 3 | 3 | 0 |
| 1842bd607c38-follow-ups | 6 | 6 | 0 |
| 5a33f15a8017-follow-ups | 2 | 2 | 0 |
| 5d08f129c8c7-follow-ups | 3 | 3 | 0 |
| ad4d67685aed-follow-ups | 4 | 4 | 0 |
| c1e68009e4dc-follow-ups | 6 | 6 | 0 |
| c1e68009e4dc-scheduled-retro | 3 | 2 | 1 (drained) |
| dcf488b4b56c-fleet-orchestrator | 3 | 1 | 2 (t35 `ended`, a drained) |
| dcf488b4b56c-follow-ups | 5 | 5 | 0 |
| dcf488b4b56c-relais-modularise | 6 | 6 | 0 |
| total | 41 | 38 | 3 |

Pending, given up again: none (no event has `failed_said` set). The 3 others
sit at attempts 0, state `started`, their last run the pre-re-arm failure
(exit 1, no result): no pass ran them again, most likely because the map had
moved on (t35 reached done through another event, and later drain events
replaced the drained ones). Nothing is stuck; this is a reading of the store,
not a proven cause.

Causes checked: no `network_down` line in any pass log since 2026-12-11, so no
second outage; no re-armed event spent attempts again, so the pre-#862 binary
did no harm (installed relais is 0.108.0, which holds #862); no fold run
failed on its own. The target is met, so no ticket is filed.
