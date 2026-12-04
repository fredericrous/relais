---
canonical: greengate:docs/plans/2026-12-04-stall-clock-seam.md
canonical-plan-id: p-01M90N43M60ECGGENXVQMW6KCV
ticket: greengate:follow-ups/f11-stall-clock-seam
phases: [3]
status: active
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

Phase 3, not yet run against the published crate.
