---
ticket: relais:follow-ups/f91-reap-unclaimed-out-parameter
status: done
---
# reap_unclaimed returns the reaped ids

## Problem
`AdmissionState::reap_unclaimed` fills `report: &mut ReconcileReport`, an
output parameter (`functions.no-hidden-side-effects`).

## Change
`reap_unclaimed(&mut self, now) -> Vec<String>` returns the reaped ids;
`reconcile` assigns them to `report.unclaimed_reaped`. Behaviour is unchanged.

## Verification
`cargo test -p greenlift-admission`, clippy.

## Code review
backend

## Result
`cargo test -p greenlift-admission`: expected the reap tests (`unclaimed_reaped`
asserted at reconcile.rs) to pass unchanged; actual: all passed, 0 failed.
Clippy runs in the pre-commit gate (deferred to CI on a busy host).
