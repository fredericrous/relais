+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["homey-quill-each-tick-claims-a-ticket-on-the-primary-before"]
repos = ["relais"]
+++
# A lapsed lease is taken over and the old session is fenced

## Question

A tick-launched lease that lapses (30 minutes without a renewal) may be taken
over: a peer that can run the ticket claims it at a higher epoch and starts a
session from `origin/prog/<slug>/<id>`, or from the base when nothing was
pushed. A hand claim is left alone for 8 hours after its last renewal, as
today. Fence the old session four ways: the first thing a pass does is resume
its own rows and SIGTERM a session answered `lease_lost`; the relais
`PreToolUse` hook, for a tick-launched session whose last confirmed renewal is
30 minutes old by the wall clock, resumes the lease first and denies the tool
call on `lease_lost` or an unreachable primary; a report written under the old
epoch is refused; and no step force-pushes a `prog/` branch. A session with a
terminal attached is only warned.

## Look at

- lanky-bay's Resolution (point 3), homelab an-t11's Resolution.
- the relais hook's claim pass, `shared_state/node.rs` (`refresh_session`).

## Answer looks like

`cargo test -p relais --test fleet_takeover` passes with an injected clock: a
lapsed lease is taken over once; the old holder's next tool call is denied, its
report refused; with no taker, the old holder resumes and goes on.
