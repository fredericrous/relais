---
status: active
branch: prog/fleet-orchestrator/bright-fiord-programme-crate-eprintln-calls-left-panic-on-a-c
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/bright-fiord-programme-crate-eprintln-calls-left-panic-on-a-c
plan-id: p-01MB7GRM4Y0WA6D6K6XNBVTMVC
---
# Programme crate survives a closed stderr

## Review panel

👉 **Decide:** none — approve if a crate-wide lint is wanted over per-item ones.
📍 relais · 1 phase · 1 release · 452 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Changed by review:** the test pins `HOME`, `--root` and the sweep script; Behaviour covers this crate only.
**Verdicts:** 4 approve, codex approve-with-changes; 1 carried; words 422 → 452 (×1.07).

## Picture

```
greenlift-programme, a warning line, stderr a pipe whose reader has gone

  before   eprintln!         -> panic, exit 101, the step is cut short
  after    programme::say    -> line dropped, usual exit code
           lib.rs denies clippy::print_stderr -> a new eprintln! fails lint
```

The picture shows what one warning line of the crate does to its command when
nobody reads stderr, before and after, and what keeps it that way.

## Goal

No line the `greenlift-programme` crate prints on stderr can end a command
with 101 because stderr is closed, and the lint refuses a new one that could.

## Non-goals

- No line's text or order changes.
- The `eprintln!` calls of the `greenlift` crate: the open ticket shy-walrus
  owns those of the tick path.

## Code review

- relais: backend, lang:rust, unix (tui left out: no output change)

## Behaviour

With stderr open, output is unchanged. With it closed, a stderr line of the
`greenlift-programme` crate is dropped and the command goes on. The `greenlift`
crate's own `eprintln!` calls can still end it with 101 (see Non-goals).

## Phases

- [x] Phase 1: in `crates/greenlift-programme/src/programme/`, print through
  `say::say` at every `eprintln!`: `disk_floor.rs` (3), `main_ci.rs` (1),
  `outage.rs` (1), `reap.rs` (2, in a test), `reap/give_back.rs` (1),
  `stranded/spawn.rs` (1), `sweep_spawn.rs` (3), `watch/resume.rs` (1). Put
  `#![deny(clippy::print_stderr)]` in `crates/greenlift-programme/src/lib.rs`
  and remove the four item-level denies it makes redundant (`disk_floor.rs`,
  `reap.rs`, two in `crates/greenlift-programme/src/programme/worktree_budget.rs`).
  Add the test below to `crates/greenlift/tests/programme_drive.rs` and a
  fragment, `changes/programme-crate-survives-closed-stderr.md`.

The deny is an attribute of `lib.rs`, not a line of `Cargo.toml`: the crate
inherits `[workspace.lints]`, and cargo refuses a package that both inherits
and adds lints. The two lines in a `reap.rs` test are converted too, because
the gate lints test targets.

## Verification

- A new test runs `programme tick --quiet --root <world>` on a stopped fleet,
  with `HOME` in the world and `GREENLIFT_SWEEP_SCRIPT` a missing file (a stop
  does not skip the sweep step), with stderr open then a
  pipe whose reader has gone, and compares exit code and stdout. Two paths
  that are directories make its writes fail: `orchestrator/sweep.stamp` (the
  `could not write` line of `sweep_spawn.rs`) and `orchestrator/disk-low.json`
  with the floor at 1 GiB (the `could not remove` line of `disk_floor.rs`).
  The open run must show both lines. On the old sources the closed run ends
  with 101.
- `grep -rnE 'eprint(ln)?!' crates/greenlift-programme/src` finds only the
  comments that name the macro.
- `cargo clippy -p greenlift-programme --all-targets -- -D warnings` passes,
  and fails with an `eprintln!` put back into `outage.rs`.
- The repository's gates pass.

## Decision log

- 2027-01-01: `stranded/spawn.rs` is converted here although shy-walrus also
  names it: a crate-wide deny cannot land with it left. decided-by: agent
  (ADR-0080).

## Outcome

Observed on 2027-01-01, rebased on 9738cb1f2a:

- `cargo test -p greenlift --test programme_drive closed_stderr`, new test on
  the old sources: failed, `left: Some(101)`, `right: Some(0)`, with both
  warnings shown. On the new sources: 5 passed.
- `cargo clippy -p greenlift-programme --all-targets -- -D warnings`: passed.
  With an `eprintln!` put into `outage.rs`: refused at `outage.rs:194`.
- The `grep` finds only the comments of `lib.rs` and `say.rs`.
- relais run `run-663f8d896ccb4-e539`: `budget_exhausted`. fmt, clippy and the
  cycle checks passed; the `cargo test` gate reached its 30 min limit on a busy
  host with no failed test, and its retry was cut by the run's wall clock.

- relais run `run-663fa01708e43-13f89`, verifying the same candidate:
  `budget_exhausted` in the same way; its retry was cut in the `greenlift-verify`
  unit tests, with no failed test before that.

## Implementation review

- implementation-review: approve-with-changes (109k, 56 s); the test now names its two files, and the full gate is still owed.
- backend: approve (53k, 29 s); unix: approve (46k, 19 s).
- lang:rust: approve-with-changes (48k, 18 s); `say` in a `reap.rs` test is deliberate: the ticket wants no `eprintln!` in `src`.
- Delta: lang:rust approve; implementation-review approve-with-changes, open only on the gate result and this status.

## Handoff

2027-01-01, held, no PR opened: both relais runs ended `budget_exhausted`, and a
ticket session reports a run that is not accepted as held. The change is
complete, reviewed and pushed, and the ticket is closed on this branch. Next:
get one full `cargo test` pass on this tree (the gate needs more than its
30 min limit while the host is busy; the pull request's CI runs it too), record
it here with `status: done`, open the PR from this branch and merge on green.

## Full reviews (reference)

- backend: round 1 approve-with-changes (2, applied; 51k, 90 s); round 2 approve (36k, 27 s).
- lang:rust: round 1 approve-with-changes (1, applied; 46k, 84 s); round 2 approve (26k, 29 s).
- tui: round 1 approve-with-changes (1 high, the test could start the real worktree sweep, applied; 38k, 56 s); round 2 approve (24k, 24 s).
- unix: round 1 approve-with-changes (2, applied; 44k, 57 s); round 2 approve (24k, 20 s).
- codex: approve-with-changes (1 medium, carried into implementation: the disk line needs 2 GiB free on the host; the test also stubs the reclaim commands).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=4f3f75ff7ee3 -->
