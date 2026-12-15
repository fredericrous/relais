+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A command releases a drift hold

## Question

Filed from f116's Resolution. When a fold answer says `drift: contradicts` and no `pause` lands on the map, `Entry.drift_hold` stops every later pass from starting tickets until a pass sees any `pause`. Today the release is "add a pause, then remove it". Should `relais programme` have a dedicated release command that clears the hold, and does a hold ever happen often enough to need one?

## Look at

- `programme/drive.rs` (`Entry.drift_hold`), `cli/programme/drive.rs` (`settle`), `cli/programme/drift.rs` (where the hold is set and cleared).
- The notifier's `HELD … no pause seen` page, which prints the release steps (`programme/notify.rs`).

## Answer looks like

Either a command that clears the hold and says what it cleared, with a test, or a measured count of holds showing none has happened, and the ticket closes with no change.

## Resolution

gist: no command; no drift hold has ever happened, and the release steps already print.

- Count, 2026-12-15, from `~/.local/state/relais/orchestrator/events.jsonl` (321 lines): 0 `drift_contradicts`, 91 `drift_missing`. No `drive/*/events.json` entry has `drift_hold: true`. The hold needs a `contradicts` with no `pause`; none has occurred.
- The hold clears itself on the first pass that sees any `pause` (`drift::read`), and the stderr line and the `HELD … no pause seen` page both print "add a pause to docs/programmes/<slug>/map.md, then remove it". A command would add a surface for an event that has not occurred.
- Reopen when: `drift_contradicts` with no `until` shows in the ledger and a person had to hand-edit the map to release it (`set status = "open"` here).
