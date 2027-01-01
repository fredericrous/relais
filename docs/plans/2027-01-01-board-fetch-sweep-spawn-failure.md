---
status: active
branch: prog/fleet-orchestrator/hidden-bean-a-spawn-failure-of-the-board-fetch-also-triggers
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/hidden-bean-a-spawn-failure-of-the-board-fetch-also-triggers
plan-id: p-01MB9M9995CFC2YCHGHVJV9QVG
---
# Board fetch sweep skips spawn failures

## Review panel
📍 relais · 1 phase · 425 words · next: implement Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (2 carried).
**Verdicts:** 2 approve, 2 approve-with-changes; 1 carried; words 331 → 425 (×1.28).
👉 **Decide:** none — growth past ×1.25 kept (decided-by: agent): the maintenance flag and `next:` line protect the dry run.
**Changed by review:** dry-run fetch adds `--no-auto-maintenance`; dry-run `next:` keeps `--no-prune`.

## Picture
```
board fetch ends without git's own exit
    |
    +- never spawned ------> no sweep: nothing of ours is locked
    |
    +- stopped after spawn -> sweep refs/remotes/origin, refs/tags
                               |
                               +- --prune (write): + packed-refs files
                               +- --no-prune (dry): packed-refs left
```
The sweep removes only what a fetch of ours could have locked.

## Goal
`greenlift programme stranded` no longer removes another git's fresh locks when its own board fetch never started.
A `--dry-run` pass, whose fetch is `--no-prune`, no longer removes `packed-refs.lock` or `packed-refs.new`.

## Non-goals
- The sweep's walls, clock slack and messages are unchanged (the dry run's `next:` command after a failed fetch gains `--no-prune`).
- The `refs/remotes/origin` and `refs/tags` sweep of a stopped fetch is unchanged.

## Code review
- relais: backend, lang:rust, unix (tui left out: the one `next:` change only adds a flag)

## Behaviour
- `ReadFailure` (greenlift-programme `reap.rs`) gains `Unstarted(String)`: the process could not be spawned (`RunError::Spawn`). Every other failure stays `Failed`. The other callers treat `Unstarted` exactly as `Failed`.
- `stranded/repository.rs` maps it to `CommandEnd::Unstarted`, which prints as `NotRun` does (`git: spawn: …`) and does not count as a stopped fetch: no sweep, no "clearing" line. `CommandEnd::without_exit` is renamed `stopped_after_spawn`, with its doc, since `Unstarted` has no exit status either and answers false.
- `clear_fetch_locks` takes the pass's `Effects`: under `DryRun` it looks at neither packed-refs file.
- The dry-run fetch also passes `--no-auto-maintenance`: otherwise its auto gc could run `pack-refs`, which locks `packed-refs`. The arguments come from one function of `Effects`.
- `read_again` follows the pass's `Effects`: under `DryRun` the `next:` line of a failed fetch ends `fetch origin --no-prune`.

## Phases
- [ ] Phase 1 — tell a spawn failure apart and skip the packed-refs files on a dry run, with tests: `crates/greenlift-programme/src/programme/reap.rs`, `crates/greenlift-programme/src/programme/reap/push.rs`, `crates/greenlift-programme/src/programme/reap/lossless.rs`, `crates/greenlift-programme/src/programme/stranded/turn.rs`, `crates/greenlift-programme/src/programme/stranded/forge.rs`, `crates/greenlift-programme/src/programme/stranded/act.rs`, `crates/greenlift/src/cli/programme/stranded/repository.rs`, `crates/greenlift/src/cli/programme/stranded/repository/tests.rs`, `features/stop-a-running-command.md`, `changes/stranded-sweep-spawn-failure.md`

## Verification
- Unit test: `fetch_board` under `Effects::Write` on a real repository with a fresh ref lock, its command a path that does not exist: error is `CommandEnd::Unstarted`, the lock and a fresh `packed-refs.lock` stay. On today's code both are removed.
- The wall test's stub also creates `packed-refs.lock` and `packed-refs.new`: under `DryRun` they stay and the ref lock goes; under `Write` all three go.
- `a_program_that_cannot_start_is_said_as_a_sentence` expects `Unstarted`.
- Unit test of the fetch arguments: `DryRun` has `--no-prune` and `--no-auto-maintenance`; `Write` has `--prune`.
- `cargo test` for both touched modules and `programme_stranded`, and `cargo clippy --all-targets -- -D warnings` for both crates; the workspace suite is the push gate's and CI's.

## Implementation review
- implementation-review: approve-with-changes on `ce7a2c851` plus the handoff. Open: record observed results and tick Phase 1; correct the two `next:` lines of this plan (dry run adds both flags, a write pass prints `--prune`); add `## Features`.
- backend, unix: approve. lang:rust: approve-with-changes, 2 low, open: `stopped_after_spawn` doc sentence on `Interrupted`; the fetch `next:` test should iterate `NotRun` and `Unstarted`.
- The ticket is held (`run-664095630fe7f-dcf8`, `budget_exhausted`): these are for the relaunch.

## Full reviews (reference)
- backend: round 1 approve-with-changes (3 findings, applied), round 2 approve. 57k + 40k tokens, 57s + 41s.
- lang:rust: round 1 approve-with-changes (2, applied), round 2 approve-with-changes (1 low: update the DryRun `next:` assertions; carried). 54k + 48k.
- tui: round 1 approve-with-changes (1, applied), round 2 approve-with-changes (1 low: assert `next:` under both effects; carried). 43k + 23k.
- unix: round 1 approve-with-changes (1, applied), round 2 approve. 56k + 40k.
- codex: approve-with-changes, 2 medium, both carried: render the `next:` line from the same argument function as the fetch (so it also keeps `--no-auto-maintenance`); run the affected tests locally, since in `rnd` mode push and PR CI run no test suite.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=cc4b10f40fd9 -->
