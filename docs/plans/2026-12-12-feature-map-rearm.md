---
status: done
branch: prog/follow-ups/f87-feature-map-rearm
repos: [relais]
ticket: relais:follow-ups/f87-feature-map-rearm
---
# The feature map names rearm and the free-run rule

## Goal

`features/work-programme-tickets.md` gains a `cli:relais programme rearm` scenario, its After line, and two rules: the connection-error free-run rule (no attempt, no daily cap, 600 s retry, 24 free runs, a programme's first `network_down` line of a UTC day, paged) and rearm's lock and slug behaviour. Source: t36 Resolution.

## Features

`features/work-programme-tickets.md`: Scenario `cli:relais programme rearm`; three new Rules (free runs, busy lock, slug refusal).

## Verification

- `greencrag check` → expected `ok`, exit 0; actual: `ok`, exit 0.
- Each claim read against code: 24 free runs and 600 s in `programme/drive.rs`, six error strings in `launch.rs`, busy-lock and slug handling in `cli/programme/rearm.rs` (reviewer confirmed).

## Code review

Declared code review for relais: none — a feature-map text change.

## Implementation review

- implementation-review: round 1 approve-with-changes, all fixed; delta approve-with-changes (plan wording), fixed.
