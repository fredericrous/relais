---
status: active
branch: prog/fleet-orchestrator/lanky-dingo-a-launch-that-cannot-be-spawned-is-tested
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/lanky-dingo-a-launch-that-cannot-be-spawned-is-tested
plan-id: p-01MB5YBE5216YZH5KP1EHQS1RA
---
# Test a launch that cannot be spawned

## Review panel

👉 **Decide:** none — approve if a fake spawn error is enough to hold the arm.
**Changed by review:** Verification names the test command.
📍 relais · 1 phase · 263 words · next: Phase 1: two tests. Panel: backend, tui, unix (sonnet-5-6).
**Verdicts:** 2 approve-with-changes, 1 approve; 2 carried; words 251 → 263 (×1.05).
(lang:rust approved in round 1; codex: not run.)

## Picture

```
 launch -> run_within -+-> Ran { code }               (tested today)
                       +-> Err(NotFound)    -> bounce   (new test)
                       +-> Err(Interrupted) -> no hold  (new test)
```

The fake launch used to answer only with an exit code or a timeout; after
this plan it also fails to spawn, and both outcomes of that arm are held.

## Goal

`counts_as_failed` (`crates/greenlift/src/cli/programme/drive/start.rs`) has
an `Err` arm that no test reaches except through the timeout, which takes
another branch of `start_one`. Hold both sides of it.

## Phases

- [ ] Phase 1 — two tests and one fake fault, then the ticket's Resolution:
  `crates/greenlift/src/cli/programme/drive.rs`,
  `docs/programmes/fleet-orchestrator/lanky-dingo-a-launch-that-cannot-be-spawned-is-tested.md`

## Change

- `LaunchFault` gains `CannotSpawn(std::io::ErrorKind)`; `FailsToLaunch::run_within`
  counts the launch and returns `Err(kind.into())` for it.
- `a_launch_that_cannot_be_spawned_is_bounced_after_hold_cap`: `NotFound`,
  `HOLD_CAP + 2` passes, `HOLD_CAP` launches, the ticket bounced, each counted
  reason `launch failed: <the error's text>`.
- `a_launch_whose_spawn_is_interrupted_records_no_hold`: `Interrupted`,
  `HOLD_CAP + 1` passes, as many launches, `store.holds` has no `t1` record.
  No signal is raised, so only the error kind excludes it.

## Non-goals

- Any product code, and the other leftovers of dizzy-dome (the fake's `cut`
  bool is jolly-bale).

## Verification

- `cargo test -p greenlift -- a_launch_that_cannot_be_spawned spawn_is_interrupted` reports the
  two new tests by name, 2 passed.
- Mutation: `Err(_) => false` in `counts_as_failed` fails the `NotFound`
  test; `Err(_) => true` fails the `Interrupted` test; then restored.
- `cargo fmt --check`, `cargo clippy -p greenlift --tests -- -D warnings`,
  and the repository's push gates.

## Code review

- relais: lang:rust (the others left out: test-only, no behaviour or output change)

## Outcome

Held, Phase 1 open. Observed:

- The named tests (`--bin greenlift`): 2 passed.
- `Err(_) => false`: the `NotFound` test failed, the other passed.
  `Err(_) => true`: the `Interrupted` test failed, the other passed. Restored.
- `cargo fmt --check` and `cargo clippy -p greenlift --all-targets -- -D
  warnings`: clean.
- Full gates: not green yet. relais run `run-663ec85fe3296-3b50` ended
  `budget_exhausted` while queued for a host slot.

## Implementation review

- implementation-review: approve-with-changes. Verification filter and results fixed; ticket Resolution deliberate: held until the full gates pass.
- code-review lang:rust: approve, 1 low, fixed: the assertion that could not fail is gone.

## Full reviews (reference)

- Round 1: backend approve-with-changes (40k, 24 s): #1 name the test command (accepted). lang:rust approve (44k, 97 s). tui approve (36k, 20 s). unix approve (30k, 25 s).
- Round 2: tui approve; backend and unix approve-with-changes, the same finding: the `cannot_be_spawned` filter also matches `a_launcher_that_cannot_be_spawned…` (carried: run with `a_launch_that_cannot_be_spawned`). lang:rust slice unchanged.
- codex: not run (ticket session, test-only change).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=98f6c9326ce7 -->
