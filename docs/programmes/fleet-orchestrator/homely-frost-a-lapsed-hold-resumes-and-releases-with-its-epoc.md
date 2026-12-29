+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a lapsed hold resumes and releases with its epoch on a real primary

## Question


On a real shared primary, check that a lapsed hold can be resumed and then
released with the resumed epoch. Needed before any node goes `external`; the
tests so far run on a `FakeState`.

Filed by the fold of flat-candle (PR #1594), from its leftovers.

## Look at

- `crates/greenlift/src/shared_state/tick.rs`: `renew`, `give_back_lease`.
- [flat-candle](flat-candle-renew-answering-lost-drops-the-lease-it-resumed.md).

## Answer looks like

A run against the deployed primary: lapse a hold, resume it, release it with
the resumed epoch; the row ends released. Facts and commands in the Resolution.
