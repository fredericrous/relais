---
status: active
branch: prog/fleet-orchestrator/shy-walrus-tick-path-and-stranded-spawn-eprintln-calls-pani
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/shy-walrus-tick-path-and-stranded-spawn-eprintln-calls-pani
plan-id: p-01MB7VB61DMNQJCE4XKWDFWR25
---
# Tick survives a closed stderr

## Review panel

👉 **Decide:** none — approve if converting whole modules, not only the lines a tick reaches, is wanted.
📍 relais · 1 phase · 795 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (1 carried).
**Changed by review:** promises limited to converted lines; stdout, later steps and `2>&1` tested; second fixture specified.
**Verdicts:** 4 approve-with-changes; 6 carried; words 623 → 795 (×1.28).

## Picture

```
greenlift programme tick 2>&1 | head       (the reader goes away)
        |
        v
  watch -> stranded start -> drive -> sweep -> notify
    |            |             |        |        |
    +------------+------ stderr line ---+--------+
                           |
        eprintln!  : panic, exit 101, later steps never run   (before)
        say()      : line lost, every step runs, usual exit   (after)
```

The picture shows a reader that closes early: today the first line written after that ends the tick, after the change only the line is lost.

## Goal

When the stderr reader has gone, no line converted here ends `programme tick`
with a panic: it runs its later steps and exits with the status its work
earned. (Lifted exception: bright-fiord converted the lines under Non-goals.) Every `eprintln!` the `greenlift`
crate can reach from `tick`, and the one in the programme crate's
`stranded/spawn.rs`, goes through a helper that drops a failed write.

## Non-goals

- The `eprintln!` calls of `greenlift-programme` outside `stranded/spawn.rs`.
  The ticket bright-fiord owned them and has landed; when planned, these were:
  `disk_floor.rs` (`tick`), `sweep_spawn.rs` (the stamp and the two lines of
  `record_pid`), `reap/give_back.rs`, `outage.rs`, `main_ci.rs` and
  `watch/resume.rs`.
- Commands the tick does not run: `rearm`, `bump`, `next`, `list`, `waits`,
  `holders`, `new-ticket` and the like.
- Any change to a line's text, to stdout or to an exit status with stderr open.

## Code review

- relais: backend, lang:rust, unix (tui left out: no line a person reads changes)

## Behaviour

With stderr a pipe whose read end is closed, `programme tick` loses only its
stderr lines: stdout carries the same kind of report, no converted line panics,
the later steps still run, and the exit status is the one with stderr open. The
Non-goals lines were the exception until bright-fiord landed. `programme
drive`, `watch`, `notify`, `check` and `greenlift orchestrator` share those
modules, so the same holds for the lines they write there. With stderr open,
every line is unchanged, byte for byte.

## Phases

- [x] Phase 1: failing tests first, then the conversion.
  - Every `eprintln!` and `eprint!` in these files goes through
    `crate::cli::ctx::say`. `eprint!` sites hold text that ends in a newline:
    they are said without adding a second one, and nothing is said when the
    text is empty.
    `crates/greenlift/src/cli/programme/drive/tick.rs`,
    `crates/greenlift/src/cli/programme/drive/intake.rs`,
    `crates/greenlift/src/cli/programme/drive/fleet.rs`,
    `crates/greenlift/src/cli/programme/drive/prepare.rs`,
    `crates/greenlift/src/cli/programme/drive/eligible.rs`,
    `crates/greenlift/src/cli/programme/watch.rs`,
    `crates/greenlift/src/cli/programme/watch/actor.rs`,
    `crates/greenlift/src/cli/programme/watch/roots.rs`,
    `crates/greenlift/src/cli/programme/watch/roots/resume.rs`,
    `crates/greenlift/src/cli/programme/notify.rs`,
    `crates/greenlift/src/cli/programme/notify/state.rs`,
    `crates/greenlift/src/cli/programme/notify/notifier.rs`,
    `crates/greenlift/src/cli/programme/check.rs` (the tick's fetches) and
    `crates/greenlift/src/cli/orchestrator.rs` (the tick's budget step).
  - `append_trip` in `crates/greenlift/src/shared_state/switch.rs`, in the
    library and out of reach of `ctx::say`, drops the error of a `writeln!` as
    `stopped` beside it does.
  - `crates/greenlift-programme/src/programme/stranded/spawn.rs` uses the
    crate's `programme::say` (landed by bright-fiord, with a crate-wide deny).
  - `#[deny(clippy::print_stderr)]` on `mod drive`, `mod watch`, `mod notify`
    and `mod check` in `crates/greenlift/src/cli/programme.rs`, on
    `mod orchestrator` in `crates/greenlift/src/cli/mod.rs`, on `append_trip`,
    and on `mod spawn` in
    `crates/greenlift-programme/src/programme/stranded.rs`. Inner denies these
    make redundant go away.
  - Tests in `crates/greenlift/tests/programme_drive.rs`, and a fragment
    `changes/tick-closed-stderr.md`.

## Decision log

- 2027-01-01: whole modules, not only the lines a tick reaches, because a
  module-level deny keeps a new `eprintln!` out and a per-line audit does not.
- 2027-01-01: `orchestrator.rs` and `check.rs` are included: the tick runs
  `tick_budget` and `fetch_all` from them.

- 2027-01-01: bright-fiord landed first (PR on main before this rebase) and
  converted the whole programme crate, `stranded/spawn.rs` included, under a
  crate-wide deny. The exception under Non-goals no longer holds, this branch
  changes nothing in that crate, and the rotation test stays.

## Verification

- `tick`, not quiet, over a root with a map that does not load and a budget
  variable that does not parse: with stderr open it says the budget warning,
  `drive failed for:` and the `notify:` line. With a closed stderr it exits
  with the same status (101 before).
- `tick` when `stranded.log` is due for rotation and cannot be rotated, and
  cannot be opened, so that no child starts: with stderr open it says
  `could not rotate`. With a closed stderr it exits with the same status (101
  before). Setup: `stranded.log` over the rotation limit with mode 0400, a
  directory at `stranded.log.1`, the orchestrator directory writable so the
  stamp is written, and the stamp removed before each run. The test asserts
  only the rotation line, so it holds for root too, whose open succeeds. With
  only `spawn.rs` reverted, it fails with 101.
- Both tests fail on the old sources with 101. The closed pipe's reader is
  dropped before the child is spawned.
- Both tests compare stdout with the open-stderr run, and the first checks the
  trace of a later step (a new `pass.log` line).
- The first test also runs with stdout and stderr both on the closed pipe (the
  Picture's `2>&1 | head`), and exits with the same status.
- The text of an `eprint!` site keeps its bytes with stderr open: `programme
  drive --format json` ends its notes with one newline, no blank line added.
- `cargo clippy` passes with the denies, and fails when an `eprintln!` is put
  back in `drive/tick.rs`.
- The existing suites `programme_drive`, `programme_watch` and
  `programme_claims` pass: lines with stderr open are unchanged.

## Observed

2027-01-01, by hand on the committed sources:

- The two tick tests pass. They fail with 101 when every converted source is
  reverted, the rotation test with only `spawn.rs` reverted, the budget test
  with only the `daily_warnings` line of `orchestrator.rs` reverted.
- Clippy passes for both crates, all targets, and fails on `print_stderr` with
  an `eprintln!` put back in `orchestrator.rs`, and in `drive/tick.rs`.
- `drive --all --dry-run --json` over a due removed repository writes
  `would clone alpha` and one newline on stderr, no blank line, and keeps it
  off stdout (`programme_repos.rs`, a file the phase did not name).
- In full, before the rebase on bright-fiord: `programme_drive` 139,
  `programme_watch` 39, `programme_claims` 58, `programme_repos` 37 and
  `programme_stranded` 23 tests pass. After the rebase and the review fixes:
  clippy, the 7 closed-stderr tests, the notes test and the 411 unit tests of
  orchestrator, watch, notify and drive pass.

## Implementation review

- implementation-review (opus): approve-with-changes, then its delta the same; test helper, feature map and clippy trial fixed, plan corrected here (152k + 61k).
- backend (sonnet): approve-with-changes twice; `deliberate:` a once-only line lost to a closed stderr counts as said, left to a follow-up ticket (112k + 55k).
- lang:rust (sonnet): approve-with-changes, both fixed, delta approve (108k + 27k). unix (sonnet): approve (98k, 103 s).

## Handoff

2027-01-01, held with Phase 1 implemented and reviewed:

- Held because relais run `run-663fb76bfa7b2-178ef` ended `budget_exhausted`
  (wall clock, in its `plugin-test` gate), and a run that does not end accepted
  holds the ticket. Its candidate was applied by hand, then changed by the
  rebase and the review.
- Not done: no verdict from `plugin-test`, no Resolution, no pull request.
- Next: write the ticket's Resolution with `status = "closed"` and the leftover
  named under Implementation review, set `status: done` here, run the delta the
  ticket edit makes due, land, open the pull request and merge on green.

## Full reviews (reference)

- backend (sonnet): round 1 approve-with-changes (3 findings, applied; 96k, 157 s); round 2 approve-with-changes (1 low, carried: also remove `stranded.pid` before each run of the second test; 34k, 31 s).
- lang:rust (sonnet): round 1 approve-with-changes (3, applied; 71k, 173 s); round 2 approve-with-changes (2, carried: a second, loadable map for the `pass.log` line; an `eprint!` fixture with non-empty notes; 33k, 47 s).
- tui (sonnet): round 1 approve-with-changes (3, applied; 66k, 75 s); round 2 approve-with-changes (1, carried: the loadable map; 31k, 32 s).
- unix (sonnet): round 1 approve-with-changes (2, applied; 68k, 109 s); round 2 approve-with-changes (1, carried: the loadable map; 34k, 32 s).
- codex: approve-with-changes, 1 medium, carried: remove `orchestrator/budget.json` before every run of the first test, since the budget warning is said once a day.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=d2af43d09af2 -->
