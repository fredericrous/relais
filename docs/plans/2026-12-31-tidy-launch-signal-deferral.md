---
status: done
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
5. The second hint line (`REPEAT`) names the 60 s limit: "another Ctrl-C is
   not needed (60 s limit per git command)", 78 columns. Fixed.

## Code review

relais: none — a signal-handling tidy in one launch module and its test helper.

## Verification

- `cargo test -p greenlift --test programme_launch`: the SIGTERM-during-a-held-
  fast-forward tests read both hint lines (the new `REPEAT` text), the exit
  code 143 and the claim released: passed.
- `cargo test -p greenlift --lib start` (the drive's filter drops both hint
  lines) and `-p greenlift-programme catch_up`: passed.
- Checked by reading only: the watcher-spawn failure path and the helper's
  `Drop` on a failed assertion.
- `cargo clippy -p greenlift -p greenlift-programme --all-targets -- -D warnings`: clean.

The earlier plan's decision to keep these findings (Decision log of
`2026-12-31-ctrl-c-during-launch-catch-up.md`) is reversed here on purpose for
the watcher, the helper and the hint; the public constants stay.
