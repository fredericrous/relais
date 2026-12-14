---
status: approved
branch: prog/follow-ups/f145-windows-stop-acknowledgement-flake
repos: [relais]
ticket: relais:follow-ups/f145-windows-stop-acknowledgement-flake
---
# The never-acknowledged stop test bounds its spawn wait as a failure

## Picture

```
before: spawn wait 1 s --loaded windows runner--> native_spawn_missing (flake)
after:  spawn wait 30 s: only a real missing spawn reaches it
```

The picture shows the one number that changes: the spawn wait in one test.

## Phases

### Phase 1: lengthen the spawn wait

- In `crates/relais/src/runner/tests/native.rs`, `a_stop_that_is_never_acknowledged_ends_lost_with_no_second_attempt` sets `Waits::spawn` to 30 s, as f92 did for the other failure-only spawn waits.

## Goal

The test expects a spawn and a `stop_unacknowledged` end. A 1 s spawn wait is
not under test there (the scripted plugin answers the spawn from its own
thread), so on a loaded runner it only adds a flake.

## Verification

- `cargo test -p relais runner::tests::native` passes; the test's own time is unchanged, as the spawn answers at once.

## Non-goals

- Tests that set a short `spawn` on purpose (600 ms) keep it.

## Decision log

- 2026-12-14 — the test also sets `max_wall_seconds = 5`, because the stop's grace is the spawn wait capped by the attempt's wall time; without it the lengthened wait made the test last 30 s longer. Observed: the test passes in about 20 s with a build, and no longer waits out the grace.
