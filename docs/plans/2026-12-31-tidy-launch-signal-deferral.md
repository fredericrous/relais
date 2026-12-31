---
status: active
branch: prog/fleet-orchestrator/glib-cider-tidy-the-low-review-findings-of-the-launch-signa
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/glib-cider-tidy-the-low-review-findings-of-the-launch-signa
---
# Tidy the launch signal deferral

## Goal

Each of the five low findings of the launch signal deferral is fixed or kept
with a stated reason; the launch tests still pass.

## Steps

1. `Deferral::start`: when the watcher thread cannot start, restore the signal
   handlers before returning the error. Fixed.
2. `Deferral::started`: ends the watcher itself before it restores the
   handlers. Fixed.
3. `STOPPING` and `REPEAT` stay public: the `greenlift` crate (the drive's
   filter and test) reads them from `greenlift-programme`, a separate crate.
   Kept.
4. `Launching` test helper: a `Drop` kills and reaps a child still running.
   Fixed.
5. The hint does not name the 60 s limit: kept, the line stays within 80
   columns and the first line already says it stops after this step.

## Verification

`cargo test -p greenlift --test programme_launch` and `cargo clippy`.
