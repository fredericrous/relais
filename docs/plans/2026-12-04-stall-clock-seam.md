---
canonical: greengate:docs/plans/2026-12-04-stall-clock-seam.md
canonical-plan-id: p-01M90N43M60ECGGENXVQMW6KCV
ticket: greengate:follow-ups/f11-stall-clock-seam
phases: [3]
status: done
---
# A clock seam for the slot line's stall (pointer)

Part of [A clock seam for the slot line's stall](https://github.com/greenharness/greengate/blob/main/docs/plans/2026-12-04-stall-clock-seam.md).
The plan lives in greengate, which owns `greenharness-slots`. This
repository carries Phase 3: relais's `take()` waits in line with
`wait_in_line_clocked` on its `Sleeper`'s clock. The stalled-line test then
runs on its `ManualClock` with no real sleep, and its `holds-until` note goes.

## Code review

- relais: backend, lang:rust (unix, tui and architect left out: a test seam inside `verify::heavy`, no output change)

## Verification

Observed on this branch against `greenharness-slots` 6.12.0 from crates.io
(the `Cargo.lock` source is the registry; the greengate v6.12.0 release run
concluded success; crates.io lists 6.12.0), before the push (driven →
expected → actual):

- `cargo test -p relais --lib a_stalled_line_ends_the_wait_and_the_row_says_so`
  → passes on the manual clock with no real sleep → passed, 0.07–0.11 s per
  run (about 1 s of real sleeping before).
- The same test asserts the stall came after 1 000–1 100 ms of the manual
  clock. With `take()` put back on `wait_in_line_paced` (a throwaway edit) →
  fails → failed: "the stall came after 17930 ms of the manual clock".
- Throwaway, not committed: the test on `ManualClock::new()` (1 000 000 ms)
  under `timeout 300` → fails, does not hang → failed in 39 s (the 600 s
  budget on the manual clock, about 120 000 polls) with "the manual clock must
  start at the real now_ms()".
- `cargo test -p relais --lib verify::heavy` → 71 passed. `cargo clippy -p
  relais --all-targets -D warnings` and `cargo fmt --check` → clean. The
  stalled row and reason text assertions are unchanged and pass.
- `heavy/tests.rs` holds no `holds-until` for this seam; its one remaining
  `thread::sleep` belongs to an unrelated test (a grant poll with a 5 s
  deadline).

## Implementation review

- implementation-review (opus): round 1 approve-with-changes; the stall now proven on the manual clock (1–1.1 s bound, red at 17930 ms when unwired), verification recorded, 6.12 floor noted; delta approve (75k+24k, 76+26 s).
- backend (sonnet): round 1 approve-with-changes; registry crate proven, `millis` expects, origin-never-resets doc, rewrap; delta approve (46k+14k, 23+7 s).
- lang:rust (sonnet): approve; the same two lows, fixed (31k, 15 s).
