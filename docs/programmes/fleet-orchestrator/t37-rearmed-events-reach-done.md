+++
type = "task"
mode = "afk"
status = "open"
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
