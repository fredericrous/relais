---
status: done
branch: prog/fleet-orchestrator/arctic-cave-reap-path-eprintln-calls-panic-on-a-closed-stder
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/arctic-cave-reap-path-eprintln-calls-panic-on-a-closed-stder
plan-id: p-01MB5M5FX8ESAEBDWABV5J91TV
---
# A hand-run reap survives a closed stderr

## Review panel

👉 **Decide:** none — approve if a write that drops the error is enough for every line on the reap path.
📍 relais · 1 phase · 506 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 4 approve; 0 carried; words 364 → 506 (×1.39).
**Changed by review:** test can reach the hang; unsignalled exits tested; `print_stderr` denied on the converted code.

## Picture

```
greenlift programme reap 2>&1 | head        (the reader goes away)
        |
        v
  stderr line --> eprintln!   : panic, exit 101          (before)
  stderr line --> say()       : error dropped, run goes on,
                                exit 130 / 143 / 0 / 1   (after)
```

The picture shows a reader that closes early: today the write panics, after the change the line is lost and the reap's own status is kept.

## Goal

A hand-run `greenlift programme reap` whose stderr reader has gone exits with
the status its work earned (130 or 143 after a signal), never 101. Every
stderr line it can reach goes through a write that drops the error.

## Non-goals

- The stranded and reclaim notes (ticket sour-snail) and the launch's claim
  hand-over (ticket cosmic-parlor).
- The heading of multi-line reap errors (ticket blue-atlas): no line's text
  changes here.
- Other commands' own `eprintln!` calls. Those that share `say_notes` or the
  top-level error print get the fix with it.

## Code review

- relais: backend, lang:rust, unix (tui left out: no line a person reads changes)

## Behaviour

With stderr a pipe whose read end is closed, `programme reap` (a named map or
`--all`) loses only its stderr lines: stdout carries the same report, it does
not panic, and it exits as it would with stderr open. With stderr open, every
line is unchanged.

## Phases

- [x] Phase 1: failing test, then route the reap path's stderr writes through
  `ctx::say` (CLI) or `let _ = writeln!(std::io::stderr(), …)` (programme
  crate): `crates/greenlift/src/cli/programme/reap.rs` (its private `say` goes;
  all its `eprintln!` calls), `crates/greenlift/src/cli/programme/check.rs`
  (`say_notes` only), `crates/greenlift/src/cli/mod.rs` (the top-level
  `Err` print after dispatch),
  `crates/greenlift-programme/src/programme/reap.rs` (the uncleared-attempt
  line), `crates/greenlift-programme/src/programme/worktree_budget.rs` (the
  moved-aside line `record` prints),
  `crates/greenlift/tests/programme_drive.rs`, and a `changes/` fragment.
  Add `#[deny(clippy::print_stderr)]` on `mod reap;` in the CLI, on
  `say_notes`, on the programme crate's function holding the uncleared-attempt
  line and on `worktree_budget::record` (not module-wide there: other
  `eprintln!` calls stay).

## Decision log

- 2026-12-31: the test closes the read end before the spawn, not at the
  signal, because it is deterministic; a `say_notes` or reap line printed at
  any time then decides the exit status.

## Verification

- Phase 1: spawn a hand-run reap with a closed stderr pipe over a root that
  makes it print a note before the `git` that hangs. After the change it
  reaches the hang, is signalled (SIGINT, SIGTERM) and exits 130 or 143. Before
  the change it exits 101 at the note and no `git` hangs, so the wait for the
  hang also ends when the child exits, and asserts its status.
- Phase 1, unsignalled, stderr closed (each 101 before the change): the same
  note with no hang → exit as with stderr open, the report on stdout; a named
  map that does not load → 1; a bad `GREENLIFT_DISK_FLOOR_GIB` → 2 (the
  top-level `Err` print).
- Phase 1: `cargo clippy` passes with the `print_stderr` denies and fails when
  an `eprintln!` is put back into `say_notes`; it covers the sites no run
  reaches.

Observed on the final sources (2026-12-31):

- Old sources, new tests: all three fail, the unsignalled one with `Some(101)`
  against `Some(0)`.
- New sources: `cargo test -p greenlift --test programme_drive reap` 9 passed,
  among them SIGINT → 130, SIGTERM → 143, and unsignalled 0, 1, 2 with stdout
  equal to the open-stderr run.
- `cargo clippy -D warnings` on both crates passes; with `eprintln!` back in
  `say_notes` it fails on `print_stderr`.
- After the rebase onto `origin/main` (one test-file conflict): the same test
  command 10 passed (main added one), clippy passes, delta review approve.

## Outcome

Shipped Phase 1 as planned. The relais run stopped on its work budget while its
test gate queued for a host slot; its patch was applied and verified by hand.

## Implementation review

- implementation-review: approve-with-changes, then delta approve-with-changes; both reason comments added, plan closed here (123k+34k, 100 s).
- backend: approve, no findings (84k, 81 s). unix: approve, no findings (80k, 57 s).
- lang:rust: approve; deliberate: two inline `writeln!` kept, as `repos.rs` does, no shared helper (62k, 86 s).

## Full reviews (reference)

- backend: round 1 approve-with-changes (4 findings, all applied; 67k, 173 s); round 2 approve.
- lang:rust: round 1 approve-with-changes (3; 59k, 167 s); round 2 approve.
- tui: round 1 approve-with-changes (3; 49k, 45 s); round 2 approve.
- unix: round 1 approve-with-changes (2; 46k, 64 s); round 2 approve.
- codex: approve, no findings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=fdd030bacbeb -->
