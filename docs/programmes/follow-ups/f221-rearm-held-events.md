+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A held event can be re-armed so the next pass reruns it

## Question

A tick's event run that ends `HELD person` is never judged again: the entry
stays held. f210 (an event run now relaunches its ticket) fixes new event runs
only. Entries already emitted before it landed stay held. In relais-modularise,
t34, t35 and t36 ended on a network error and their event runs could not
relaunch them; their held entries need a verb that clears one so the next pass
reruns it. relais-modularise t34 and t35 wait on this.

Which verb clears a held event entry (for instance `relais programme rearm
{slug} {id}`, or a flag on an existing verb), and what does it refuse (a live
claim, a pause, an entry that is not held)? Also: a relaunch that fails at
launch rather than at claim should end the event run `HELD wait`, not
`HELD person`.

Filed from the f210 Resolution ("Not built"), 2026-12-17.

## Look at

- `crates/greenlift-programme/src/programme/drive.rs`: where a held event
  entry is recorded and where the pass skips it.
- `docs/programmes/fleet-orchestrator/t36-rearm-given-up-events.md` and
  `t37-rearmed-events-reach-done.md`: the same idea for given-up events; reuse
  or merge, do not build twice.
- `docs/programmes/follow-ups/f86-rearm-json-and-dry-run.md`.

## Answer looks like

A test holds an event entry, runs the verb, and the next pass reruns the
event. A live claim, a pause and a non-held entry are refused. A launch failure
ends the run `HELD wait`.
