+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A tick's event run cannot relaunch the ticket it is told to

## Question

The `ended` / parked event brief (`drive.rs`, the "relaunch it: `relais
programme claim {slug} {id} --session {session}` then `… launch … --detach`"
lines) tells the model run to claim and launch. On a `standing` or `approved`
map, `claim` refuses it with exit 8 "is driven by the tick": `claim` passes only
inside a pass (`drive::in_pass`, `RELAIS_DRIVE_PASS=1`), and
`launch::claude_code::strip_inherited` removes that variable from every
session it starts, the event run included. The brief's prescribed path cannot succeed.

Seen 2026-12-17: decisions follow-ups f124 (parked for 434 hours, its branch
holds finished work) was refused for session `011728a3…`, and also with
`RELAIS_DRIVER_SESSION`. The run had to hold the ticket instead of relaunching it.

How should an event run that the tick starts relaunch a ticket? One option is
a run-scoped proof that `claim` and `launch` accept for that one ticket.
Another is that the run answers "relaunch" and the next pass does the claim
and launch.

## Look at

- `crates/greenlift-programme/src/programme/drive.rs`: the event briefs near
  line 1083 to 1101, plus `in_pass` and `PASS_ENV`.
- `crates/greenlift-programme/src/programme/launch/claude_code.rs`:
  `strip_inherited`.
- `crates/relais/src/cli/programme.rs`: `refuse_tick_driven` and its caller in `claim`.

## Answer looks like

A test drives a parked ticket on a `standing` map through its event run. The
relaunch the brief prescribes then starts the ticket session. Before the fix,
the same test fails on the claim with exit 8. A ticket session still cannot
claim another ticket.

## Resolution

gist: an event run the tick starts carries `RELAIS_DRIVE_GRANT=<slug>/<id>` for its own ticket, and `claim` and `launch` accept it on a tick-driven map.

The run-scoped proof (the first option). `drive::permitted` yields to the pass or the grant; `strip_inherited` removes the grant from every ticket session, so a ticket session cannot claim another ticket. Pause, kill switch and live-claim refusals are unchanged. Tests in `programme_relaunch.rs` drive a ticket on a `standing` map through the granted relaunch (starts), and refuse a wrong or missing grant (exit 8), a pause, and a live claim held by another session.

Not built: held entries already emitted (a `HELD person` event is never re-judged) are not re-armed by this change; a verb that clears a held event entry so the next pass reruns it is a follow-up. A relaunch that fails at launch rather than at claim should end the event run `HELD wait`, not `HELD person`.
