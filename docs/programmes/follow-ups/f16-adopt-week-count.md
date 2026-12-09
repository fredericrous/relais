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

gist: from the 11-25 reinstall, 86 of 96 handoffs were taken over (83 within 10 s), none expired beside a live successor, and 2 were never adopted; #717 has since retired adoption, so no next change.

2026-12-09. Window: the 7 days from the plugin reinstall the map names,
2026-11-25 22:19 +0100 (plugin 0.86.0; adoption shipped in v0.81.0).
Source: `~/.local/state/relais/claims/log.jsonl`, each `create` of a
`handoff` claim and the next event on the same ticket. A successor is the
session whose transcript starts in the same `~/.claude/projects/`
directory within 10 min of its predecessor's last line.

- 96 relayed handoffs: 86 taken over as `work` by the successor, 6
  swept as `handoff`, 3 expired, and 1 (f122) whose next event is a
  sweep of a `work` claim by its successor at its end: the log has no
  takeover for it, so the hold is inferred from that sweep.
- Taken within 10 s of the successor's first transcript line: 83 of the
  86 takeovers (80 at 0 s, 3 at 1 s). The other 3 took 110, 119 and
  352 s, through the retry on later reads that f12's plan
  ([2026-11-24-relayed-session-holds-its-ticket](../../plans/2026-11-24-relayed-session-holds-its-ticket.md))
  describes.
- Expired while the successor was alive: 0 (target 0). The 3 that
  expired (f149 twice, t10-pilot-measure) had successors whose last
  transcript line was 20 h or more before the expiry.
- Never adopted while the successor was alive: 2, both swept rather
  than expired. code-size-signals t02-native-tooling (successor
  d4ed13ba, alive 87 min) and t13-pilot-duro-app (successor 2cf97a8d,
  alive 25 min) kept their handoff until the successor's process ended,
  which swept it. Both successors ran in `~/Developer/Perso`, outside
  any repository, and worked the map of another repository. The likely
  cause is that the plugin's read from there adopted nothing, but the
  adopt events that would confirm it are gone (next item). Of the other
  4 sweeps, 2 had no relayed successor (the next session started 4.5 h
  and 12 h later) and 2 had a successor that ended before the sweep.
- `adopt` errors: not countable. The `relais.programmeEvents` list keeps
  the last 200 events, and no `adopt` event is left in it: the claim log
  above stands in for them.

Before the reinstall, between v0.81.0's release (11-24 10:41 +0100) and
11-25 22:19, 13 handoffs expired. In 4 of them the successor's
transcript ran on 44 min to 10 h past the expiry, as in f12.

Verdict: the adoption worked except when the successor ran outside a
repository; no handoff lapsed beside a live successor.
The 2 misses would have called for a next change, adoption keyed on the
previous session alone rather than on where the successor runs, but
nothing is left to change. On 2026-12-04 the drive-only programme
removed handoff reservations, `relais programme adopt` and the plugin's
adoption (#717, v0.103.0, plan
[2026-12-04-retire-single-ticket-leftovers](../../plans/2026-12-04-retire-single-ticket-leftovers.md)),
since a driver now launches each ticket session with the claim handed
over (ADR-0092).
