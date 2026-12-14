+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Preflight passes away = false, so the slot-wait and hysteresis signals are never wired

## Question

Filed from t40's Resolution (PR #1003). Preflight passes `away = false` to `Placement::decide`, and the hysteresis state is not persisted between runs. `decide` has no slot-wait input at all (`crates/greenlift-ledger/src/placement.rs:131`), so t08's rule that a slot wait over 60 s also sends an eligible run away is not wired. Without persisted state the 0.5 return threshold is never used either. Every recorded worker run is `laptop` today because worker runs are `not-opted-in` over the limit until t02 lands (t40's Resolution), not because of `away`.

Should the away state and the slot wait be read and persisted per run, and which ticket owns that: t02 (worker pods) or this one?

## Look at

- t08's Resolution: the leave and return thresholds and the 60 s slot-wait rule.
- t40's Resolution: "hysteresis state is not persisted between runs (preflight passes `away = false`)".
- t02, which makes worker runs able to leave the laptop at all.

## Answer looks like

Either the state read and persisted per run with a test that a 60 s slot wait sends a run away, or a Resolution that moves it to t02 with the reason.
