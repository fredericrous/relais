---
status: active
branch: prog/follow-ups/f87-feature-map-rearm
repos: [relais]
ticket: relais:follow-ups/f87-feature-map-rearm
---
# The feature map names rearm and the free-run rule

## Goal

`features/work-programme-tickets.md` gains a `cli:relais programme rearm` scenario, its After line, and two rules: the connection-error free-run rule (no attempt, no daily cap, 600 s retry, 24 free runs, one `network_down` line a UTC day, paged once) and rearm's lock and slug behaviour. Source: t36 Resolution.

## Verification

`greengate` docs checks pass on the changed file.

## Code review

Declared code review for relais: none — a feature-map text change.
