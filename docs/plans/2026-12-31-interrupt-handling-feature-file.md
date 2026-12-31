---
status: done
branch: prog/fleet-orchestrator/placid-bat-interrupt-handling-in-procs-rs-has-no-feature-fi
repos: [greenlift]
adrs: [ADR-0099]
ticket: relais:fleet-orchestrator/placid-bat-interrupt-handling-in-procs-rs-has-no-feature-fi
plan-id: p-01MB5MW90S0EX5PGJY4FT9W80T
---
# A feature file for interrupt handling

## Review panel

📍 greenlift · 1 phase · 499 words · next: Implement Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 2 approve, 2 approve-with-changes; 4 carried; words 372 → 499 (×1.34).
👉 **Decide:** none — approve if a feature file stating today's behaviour is enough.
**Changed by review:** launch holds the read guard; exit codes; definition-text rows (carried).
📄 Full reviews: [sidecar](2026-12-31-interrupt-handling-feature-file.reviews.md)

## Picture

```
signal 1 -> recorded -> SIGTERM to guarded read -> 1 s -> SIGKILL -> stop
signal 2 (same kind)
  guarded read        -> SIGKILL group at once -> command stops
  launch holds guard  -> recorded, launch stops itself
  neither             -> process ends by the signal
```

A second signal of one kind never leaves a guarded read running.

## Goal

The feature map owns the interrupt handling of
`crates/greenlift-core/src/procs.rs`, so a change to it brings its Rules into
the review.

Serves G1: "Every programme drives itself with no person in the loop": the
drive runs these commands unattended, and a signal must not leave a `git`
behind.

## Non-goals

- Any change to how a signal is handled.
- A subprocess test of the re-raise branch (ticket famed-bone).

## Code review

- greenlift: backend, lang:rust, unix (tui left out: no output change)

## Stock option

None: no script or service; a Markdown file and one test in an existing test
file.

## Behaviour

No program behaviour changes.

## Features

`features/stop-a-running-command.md` (new). Scenarios:
`first-stop-signal`, `second-stop-signal-during-a-git-read`,
`second-stop-signal-with-no-git-read`. The feature covers `procs::interrupt`
only, not `procs::terminal::on_stop_signals` (the views and `waits refresh`).
Rules, as the code stands:

- The first SIGINT or SIGTERM does not end a command that defers signals: it
  is recorded, and the command stops after its current step. A command that
  stops for the signal exits 130 (SIGINT) or 143 (SIGTERM).
- A guarded read (`run_read_with_timeout`: the reads of `reap`, `stranded` and
  the forge client, and a launch's catch-up calls to the remote) is asked to end (SIGTERM to its process group)
  and what still runs is killed 1 s later. The load's fetch is sent SIGTERM
  alone and has 2 s.
- Any other child that watches the signal is killed at once on the first one,
  with no SIGTERM and no grace.
- A second signal of the same kind while such a read is supervised cuts that
  wait short: the group is killed at once and the command lives on to stop.
- A launch, from its record to its session's start, holds the same guard as a
  read, git read or not: a repeat there is only recorded.
- A second signal of the same kind with no read supervised and no launch
  holding the guard ends the process by that signal.
- One SIGINT and one SIGTERM are two first signals.
- A signal the process inherited as ignored stays ignored.
- Without Unix signals nothing is deferred.

## Phases

- [x] Phase 1: `features/stop-a-running-command.md`, with `code:` entries
  `crates/greenlift-core/src/procs.rs:<symbol>` for `run_read_with_timeout`,
  `terminate_and_wait`, `CANCEL_GRACE`, `second_asked` and `stop_deferring`
  (the check is a substring match, so no short word such as `defer`), and in `crates/greenlift/tests/it/feature_map.rs` a
  second owner with its rows, `problems` taking the owner it names.

## Verification

- Red first: without the feature file, the new feature-map test panics with
  the owner's path and the error, not the lease-fence test's `expect` text.
- With `terminate_and_wait` renamed locally, the test fails naming that row.
- `cargo test -p greenlift --test it feature_map` passes with the file.
- `make check` passes.

## Outcome

- The new test with the feature file moved away: expected a failure naming its
  path; observed `features/stop-a-running-command.md: No such file or directory`.
- `terminate_and_wait` definition and call renamed, comments kept: expected a
  failure naming that row; observed `does not hold fn terminate_and_wait(`.
- `greencrag check` before and after: expected no new finding; observed 0 errors
  and the same 5 warnings. `greencrag for` lists the new feature for `procs.rs`
  and `launch/signals.rs`.
- `cargo test -p greenlift --test it feature_map`: passed, within `make check`.
- `make -o lint-tools check`: passed. `lint-tools` itself fails on this host
  (greenspotter 0.25.0, pin 0.24.0; ticket eerie-magpie); CI installs the pin.

## Decision log

- Phase 1 also has rows for `static READS` and the launch's
  `interrupt::reading()` call, from the panel's round 2.
- The implementation review found that "git read" was wider than the code. The
  Rules and Behaviour now say "guarded read", and state the fetch and the other
  `git` calls apart.

## Implementation review

- approve (opus, confirming Delta, 59k, 42 s): guarded reads and probe grace resolved; earlier plan-closure findings fixed. Low nit deliberate.
- backend approve-with-changes (54k, 66 s): deliberate: "stranded" also has fetch and board calls killed at once; filed as follow-up.
- lang:rust approve (45k, 17 s); unix approve after its Delta (36k, 39 s): "guarded read" matches the runners.
- Both deliberate wordings are in the report's leftovers: a fix after the confirming Delta would go unreviewed.

<!-- panel: repos=greenlift adds= reviewers=backend,lang:rust,tui,unix body-sha=a092c1955d80 -->
