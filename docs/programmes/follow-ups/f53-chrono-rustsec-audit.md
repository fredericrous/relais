+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# RUSTSEC-2026-0543 on chrono warns on every land

## Question

Every land reports RUSTSEC-2026-0543 (chrono, unmaintained/unsound) as an audit warning (an-t30, 2026-11-26; still there at t09's land, now through greenlift-core, greenlift-policy and relais). Is there a fixed chrono release, or should the three crates move off the affected API?

## Look at

- `cargo audit` output on `origin/main`.
- The chrono uses in `crates/*/src` (timestamps only).

## Answer looks like

A chrono bump that clears the advisory, or a recorded ignore with its reason and an expiry, so the warning stops repeating.
