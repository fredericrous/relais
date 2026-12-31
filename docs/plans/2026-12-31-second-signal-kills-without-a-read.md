---
status: done
branch: prog/fleet-orchestrator/famed-bone-a-second-signal-with-no-git-read-alive-still-kil
repos: [relais]
ticket: relais:fleet-orchestrator/famed-bone-a-second-signal-with-no-git-read-alive-still-kil
plan-id: p-01MB5M47F4JRZN238QQMA9A1N7
---
# A second signal with no git read alive kills

## Review panel
📍 relais · 1 phase · 405 words · next: done. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 2 approve, 2 approve-with-changes; codex 1 carried; words 356 → 405 (×1.14).
👉 **Decide:** none — approve if a hung `worktree remove` is a fair stand-in for any step with no read alive.
**Changed by review:** a wait that returns the signal; the mutation's failure message named.
📄 Full reviews: [reviews](2026-12-31-second-signal-kills-without-a-read.reviews.md).

## Picture

```
reap p: git worktree remove hangs (a write: no reading guard)
test:   SIGINT -> "stopping after the step under way"  (first: recorded)
test:   SIGINT -> handler raises with SIG_DFL          (second: kills)
assert: ExitStatus::signal() == SIGINT within 10 s; the worktree remains
```

The picture shows the order: the first signal is recorded and said, the second ends the process.

## Goal

A test runs the re-raise branch of `interrupt::defer`'s handler in a real
process: a second SIGINT with no git read alive kills greenlift.

## Non-goals

No product change. SIGTERM's slot, the read-alive branch and the `git` child
that outlives the killed process (it has its own process group) stay as they
are.

## Code review
- relais: backend, lang:rust (unix and tui left out: test code only, no change to a command's behaviour or output)

## Behaviour

New test `a_second_sigint_with_no_git_read_alive_kills_the_reap` beside
`a_second_sigint_in_the_grace_kills_a_git_that_ignores_sigterm`:

1. A hand `programme reap p` is held in `git worktree remove`, which runs
   without a `reading` guard. The setup is the one
   `a_group_sigint_during_a_hand_run_removal_finishes_it` uses, moved into a
   helper both tests call.
2. SIGINT to the reap's pid. The test waits for the line `stopping after the
   step under way`, so the first signal is delivered before the second is sent
   (two pending signals of one number would merge into one).
3. SIGINT again. The process must end within 10 s with
   `ExitStatusExt::signal() == Some(SIGINT)`. The fake holds the removal for
   60 s, so an exit inside the bound is the signal's doing. `Held::exit_code`
   gives `None` for a signal death, so `Held` gets a bounded wait that returns
   the `ExitStatus`, and `exit_code` calls it. The test keeps the helper's
   `World` alive until `Held` has dropped, since that drop reads `hung`.
4. The worktree still exists and the partial-report line was not printed: the
   process did not return through its own exit path.

The test then drops `Held`, which kills the hung fake `git`.

## Phases

- [x] Phase 1 — the helper and the test: `crates/greenlift/tests/programme_drive.rs`.

## Verification

- `cargo test -p greenlift --test programme_drive` for both tests: pass.
- With the `raise` branch of the handler removed for a moment
  (`crates/greenlift-core/src/procs.rs`), the new test fails with
  `still running after 10s`.
- 10 runs in a row of `scripts/under-load.sh 12 cargo test -p greenlift
  --test programme_drive a_second_sigint_with_no_git_read_alive_kills_the_reap`:
  10 passes, 1 test run each.
- `make check`: exit 0.

## Verification results

- Both tests (`sigint_with_no_git_read`, `during_a_hand_run_removal`): 2 passed.
- `libc::raise` removed for a moment: the new test failed with `still running after 10s`; restored.
- 10 of 10 passes under `scripts/under-load.sh 12`.
- `make check` exit 0 (2866 s), with `GREENSPOTTER_VERSION=greenspotter 0.25.0`: this host has 0.25.0, the Makefile pins 0.24.0, which CI runs.
- The shared fake holds the removal 180 s, not the 60 s of Behaviour step 3, then exits 1 without removing (the Codex finding carried into implementation).

## Implementation review

- implementation-review (opus): approve; two low plan-text findings fixed; delta approve (90k/39s, 22k/13s).
- backend (sonnet): approve, no findings (55k, 26s).
- lang:rust (sonnet): approve-with-changes, the wait moved onto `Held`; delta approve (43k/18s, 14k/7s).
- Both loaded runs and `make check` predate that move; the two SIGINT tests and clippy re-ran after it.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=70bd0134d71d -->
