---
status: done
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
- The sweep's walls, clock slack and messages are unchanged (the `next:` command after a failed fetch gains the fetch's own flags).
- The `refs/remotes/origin` and `refs/tags` sweep of a stopped fetch is unchanged.

## Code review
- relais: backend, lang:rust, unix (tui left out: the one `next:` change only adds a flag)

## Behaviour
- `ReadFailure` (greenlift-programme `reap.rs`) gains `Unstarted(String)`: the process could not be spawned (`RunError::Spawn`). Every other failure stays `Failed`. The other callers treat `Unstarted` exactly as `Failed`.
- `stranded/repository.rs` maps it to `CommandEnd::Unstarted`, which prints as `NotRun` does (`git: spawn: …`) and does not count as a stopped fetch: no sweep, no "clearing" line. `CommandEnd::without_exit` is renamed `stopped_after_spawn`, with its doc, since `Unstarted` has no exit status either and answers false.
- `clear_fetch_locks` takes the pass's `Effects`: under `DryRun` it looks at neither packed-refs file; `reftable` and `shallow.lock` (added on main by #1930) are swept under both.
- The dry-run fetch also passes `--no-auto-maintenance`: otherwise its auto gc could run `pack-refs`, which locks `packed-refs`. The arguments come from one function of `Effects`.
- `read_again` follows the pass's `Effects`: the `next:` line of a failed fetch ends `fetch origin --no-prune --no-auto-maintenance` under `DryRun` and `fetch origin --prune` under `Write`, from the same function as the fetch.

## Phases
- [x] Phase 1 — tell a spawn failure apart and skip the packed-refs files on a dry run, with tests: `crates/greenlift-programme/src/programme/reap.rs`, `crates/greenlift-programme/src/programme/reap/fetch.rs`, `crates/greenlift-programme/src/programme/reap/fetch/tests.rs`, `crates/greenlift-programme/src/programme/fetch_locks.rs`, `crates/greenlift-programme/src/programme/reap/push.rs`, `crates/greenlift-programme/src/programme/reap/lossless.rs`, `crates/greenlift-programme/src/programme/stranded/turn.rs`, `crates/greenlift-programme/src/programme/stranded/forge.rs`, `crates/greenlift-programme/src/programme/stranded/act.rs`, `crates/greenlift/src/cli/programme/stranded/repository.rs`, `crates/greenlift/src/cli/programme/stranded/repository/tests.rs`, `features/stop-a-running-command.md`, `features/work-programme-tickets.md`, `changes/stranded-sweep-spawn-failure.md`

## Verification
- Unit test: `fetch_board` under `Effects::Write` on a real repository with a fresh ref lock, its command a path that does not exist: error is `CommandEnd::Unstarted`, the lock and a fresh `packed-refs.lock` stay. On today's code both are removed.
- The wall test's stub also creates `packed-refs.lock` and `packed-refs.new`: under `DryRun` they stay and the ref lock goes; under `Write` all three go.
- `a_program_that_cannot_start_is_said_as_a_sentence` expects `Unstarted`.
- Unit test of the fetch arguments: `DryRun` has `--no-prune` and `--no-auto-maintenance`; `Write` has `--prune`.
- `cargo test` for both touched modules and `programme_stranded`, and `cargo clippy --all-targets -- -D warnings` for both crates; the workspace suite is the push gate's and CI's.

Observed on the branch rebased onto 5cdd53ecd1:
- unspawnable git under `Write`: error `Unstarted`, the ref, packed-refs and shallow locks stay. With `Unstarted` counted as a stopped fetch the test fails.
- stopped fetch: under `DryRun` both packed-refs files stay, under `Write` both go; the ref lock goes. With `packed-refs.lock` swept under `DryRun` the test fails.
- `next:` of a failed fetch: `git -C /repos/widget fetch origin --no-prune --no-auto-maintenance` under `DryRun`, `git -C /repos/widget fetch origin --prune` under `Write`.
- real run, `GIT_TRACE` on, scratch home and repository, git 2.56.1: `greenlift programme stranded --dry-run --repo r`. Expected: the dry-run fetch arguments, no maintenance. Actual: exit 0, the trace has `git fetch origin --no-prune --no-auto-maintenance` and no `maintenance` or `pack-refs`. With origin's URL broken: exit 1, `git fetch exit 128`, then `next: git -C …/r fetch origin --no-prune --no-auto-maintenance`.
- `cargo test -p greenlift-programme -- reap stranded` and `cargo test -p greenlift stranded` (`programme_stranded` included): pass. `cargo clippy --all-targets -- -D warnings` on both crates: clean.

## Features
- `stop-a-running-command`: the board fetch's Rule says a fetch that could not be spawned removes no lock, and that a `--dry-run` sweep leaves the packed-refs files.
- `work-programme-tickets`: the `next:` of a failed board fetch carries the fetch's own flags.

## Decision log
- 2027-01-02: rebased over #1930 and the reap's own fetch sweep, which landed meanwhile; `reap/fetch.rs` maps its spawn failure to `Unstarted` through the same `From<RunError>`. decided-by: agent (ADR-0080).

## Implementation review
- Before the rebase, on `ce7a2c851` (held run `run-664095630fe7f-dcf8`): implementation-review and lang:rust approve-with-changes, backend and unix approve; every finding is fixed above.
- implementation-review: round 1 approve-with-changes (3, fixed: feature file, observed results, status), Delta approve-with-changes (2 low, plan only, fixed). 114k + 51k tokens, 48s + 22s.
- lang:rust: round 1 approve-with-changes (1 low, fixed: `holds-until` note), Delta approve. 66k + 20k tokens, 32s + 9s.
- backend, unix: round 1 approve, no finding. 60k and 64k tokens, 39s and 23s.

## Full reviews (reference)
- backend: round 1 approve-with-changes (3 findings, applied), round 2 approve. 57k + 40k tokens, 57s + 41s.
- lang:rust: round 1 approve-with-changes (2, applied), round 2 approve-with-changes (1 low: update the DryRun `next:` assertions; carried). 54k + 48k.
- tui: round 1 approve-with-changes (1, applied), round 2 approve-with-changes (1 low: assert `next:` under both effects; carried). 43k + 23k.
- unix: round 1 approve-with-changes (1, applied), round 2 approve. 56k + 40k.
- codex: approve-with-changes, 2 medium, both carried: render the `next:` line from the same argument function as the fetch (so it also keeps `--no-auto-maintenance`); run the affected tests locally, since in `rnd` mode push and PR CI run no test suite.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=cc4b10f40fd9 -->
