+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the away state and the slot-wait input belong to t02, not this ticket: no run is eligible to leave the laptop until t02 lands, so persisting hysteresis and adding a slot-wait input now would change no placement; t02 wires both, with a test that a 60 s slot wait sends a run away.

- **Why t02.** t08 makes the leave and slot-wait rules bite only for an eligible run. Today the only relais-placed runs are root runs and worker runs, and t40's Resolution records that every worker run reads `not-opted-in` over the limit until t02 lands. Gates with `platform=any` are placed by greengate (ADR-0024, t42), not by relais preflight, so they are not this ticket's gap either. With no eligible run, `away` and the slot wait can only change a recorded reason, and that path does not exist.
- **What t02 must carry.** When t02 makes worker runs eligible, it reads the away state per run from the laptop coordinator, persists the hysteresis state between runs (leave at 0.75 or more, return below 0.5, a run already placed never moves), adds the slot-wait input to `Placement::decide` (`crates/greenlift-ledger/src/placement.rs`), and tests that a slot wait over 60 s sends an eligible run away. Until then `preflight` keeps passing `away = false`, and the 0.5 return threshold stays unused.
- **Not changed here.** No code, no test, no plan. t02 is an open grilling with open blockers, so this Resolution is its input; it does not decide t02's design.
