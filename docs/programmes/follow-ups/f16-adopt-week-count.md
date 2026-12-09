+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-02"
+++
# A week of relays adopts every handoff

## Question

f12 made a session a `/clear` relay starts adopt its predecessor's
handoff (`relais programme adopt`, run by the relais plugin). Once the
plugin is reinstalled with that change, does every relayed handoff become
its successor's `work` within seconds, so no handoff lapses while its
successor is alive? The count decides whether f12 is done or the adoption
needs a second trigger, such as a SessionStart hook in the Rust binary.

## Look at

- `~/.local/state/relais/claims/log.jsonl`: each `create` of a `handoff`
  claim, the `takeover` that follows (`kind = "work"`, by another session)
  and its delay, and each `expire` of a handoff.
- The plugin's `relais.programmeEvents` store: `adopt` events by result
  (`ok`, `older`, `error`).
- The session transcripts under `~/.claude/projects/`, to tell whether a
  handoff's successor was alive when the handoff expired.

## Answer looks like

Over the 7 days after the reinstall: N relayed handoffs, the number
taken over within 10 s of the successor's start, the number that expired
while their successor was alive (target 0), and the `adopt` error count.
Then one of: done, or the next change with its cause.

## Resolution

gist: done, then superseded: from the 11-25 reinstall, 87 of 90 relayed handoffs were taken within 10 s of the successor's start, and none lapsed while its successor lived; #717 retired adoption on 12-04.

2026-12-09. Window: the 7 days after the relais plugin 0.84.0, the
first installed build that carries `programme adopt`, landed in the plugin
cache (2026-11-25 11:44 +0100 to 12-02 11:44). Source:
`~/.local/state/relais/claims/log.jsonl`, each `create` of a `handoff`
claim and the next event on the same ticket; successors matched by the
session transcript in the same `~/.claude/projects/` directory that
started within 10 min of the predecessor's last line.

- 102 relayed handoffs: 90 taken over as `work` by their successor, 8
  swept (handoff) and 1 swept (work), 3 expired.
- Taken within 10 s of the successor's first transcript line: 87 of 90
  (84 at 0 s, 3 at 1 s). The other 3 took 110, 119 and 352 s: the
  retry on a later read, which the plan allowed for.
- Expired while the successor was alive: 0 (target 0). The 3 that
  expired (f149 twice, t10-pilot-measure) had successors whose last
  transcript line was 20 h or more before the expiry.
- `adopt` errors: not countable. `relais.programmeEvents` keeps the last
  200 events and none of the `adopt` ones are left in either store. The
  claim log stands in for them: no handoff in the window lapsed beside a
  live successor.

The 25 h between v0.81.0's release (11-24 10:41) and the reinstall
show the old behaviour: 15 handoffs expired, and in 4 of them the
successor's transcript ran on 44 min to 10 h past the expiry, as in f12. So the adoption worked and needed no
second trigger.

Verdict: done. No next change: on 2026-12-04 the drive-only programme
removed handoff reservations, `relais programme adopt` and the plugin's
adoption (#717, v0.103.0, plan
[2026-12-04-retire-single-ticket-leftovers](../../plans/2026-12-04-retire-single-ticket-leftovers.md)),
since a driver now launches each ticket session with its claim handed
over (ADR-0092). There is nothing left to adopt.
