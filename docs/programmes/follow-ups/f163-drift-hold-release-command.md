+++
type = "task"
mode = "afk"
status = "open"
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
