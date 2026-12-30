---
status: done
branch: prog/fleet-orchestrator/sure-lark-the-sigint-listing-test-waits-on-the-lock-not-50
repos: [relais]
ticket: relais:fleet-orchestrator/sure-lark-the-sigint-listing-test-waits-on-the-lock-not-50
plan-id: p-01MB4A57QV1GNYEATZHC47AE21
---
# The SIGINT listing test waits on the lock, not 500 ms

## Review panel
📍 relais · 411 words · next: implement Phase 1. Panel: architect, backend, rust, po, tui, unix, codex.
**Verdicts:** 7 approve-with-changes; 3 carried; words 309 → 411 (×1.33).
👉 **Decide:** none — approve if one stderr line on a contended list lock is acceptable.
**Changed by review:** `writeln!` for a closed stderr; line after 250 ms; delayed-check reproduction.

## Goal

`a_list_that_cannot_be_written_is_still_said_under_sigint` sends its signal
only once the drive is seen waiting for the repository list's lock.

## Picture

```
test: holds repos.lock
drive: read origins -> signal check -> update(): try lock
  lock held -> stderr "... waiting up to 2 s"   <- test waits for this
  retry for 2 s -> "... stayed held"
test: sees the line -> SIGINT -> exit 130, "repositories not listed"
```

The signal is never sent before the signal check. It lands inside the wait
unless the test stalls for over 1.7 s after seeing the line.

## Behaviour

When `Repos::update` has found the list's lock held 11 times (250 ms in), it
writes one line to stderr, once per call:
`greenlift: the list of repositories is in use; waiting up to 2 s`.
The seconds come from `LOCK_TRIES * LOCK_PAUSE`. It is written with
`let _ = writeln!(std::io::stderr(), ..)`: `eprintln!` panics when stderr is
closed, and this wait also runs while a checkout is being removed. An
uncontended or briefly contended call writes nothing. The wait, its length
and its error are unchanged.

Why a line: a waiter leaves no file, and the holder of an `flock` cannot see
who waits. The line matches the one `bring_back` prints for a held repository.

## Phases

### Phase 1: the line and the test

1. In `crates/greenlift-programme/src/programme/repos.rs`, write the line on
   the 11th failed try. In `crates/greenlift/tests/programme_drive.rs`,
   replace the 500 ms sleep with `drive.wait_until` on that line, the closure
   reading `world.out.join("stderr")` (it cannot borrow `drive`). Assert the
   full line occurs exactly once, and that an existing drive with the lock
   free does not print it. Add a fragment under `changes/`.

## Non-goals

No change to the lock, its timeout or signal handling. No other sleeping test.

## Code review
- relais: backend, lang:rust, unix (tui left out: one stderr line, no layout; architect: no new module or contract)

## Verification

- Without the product line, the new wait fails (`never` within 60 s, or the
  drive ends first).
- With a temporary 1 s delay before the signal check that follows the origins
  read in `Repos::refresh` (not committed), the old test fails and the new one
  passes.
- The test passes 20 runs in a row while the host is loaded by a parallel
  `cargo test --workspace`.
- `cargo test -p greenlift-programme`, `--test programme_drive`, and
  `cargo clippy --workspace --all-targets -- -D warnings`.

## Verification results

- Line removed, new test: fails with `never the listing waiting for the lock`.
- 1 s delay before the signal check: old test fails (no "not listed" line),
  new test passes.
- `scripts/under-load.sh 12`, 20 runs on 12 CPUs: 20 of 20, load 44.
- `cargo clippy --workspace --all-targets -- -D warnings`,
  `--test programme_drive`, `cargo test -p greenlift-programme`: exit 0.
- After the review fixes: clippy, `--test programme_repos` (which holds the
  free-lock silence) and the SIGINT test: exit 0.

## Implementation review

- implementation-review (opus): approve-with-changes; same-line reason, the
  silence assertion moved to a test that writes the list, `status: done` (102k).
- backend: approve-with-changes; "once per wait", 250 ms is the 11th try; no
  brief-contention test is deliberate, a timed one would be flaky (62k).
- lang:rust: approve, `io::stderr()` taken (45k). unix: approve-with-changes,
  wording fixed, its own Rule (48k).
- Delta: backend, unix approve; implementation-review approve-with-changes,
  both plan-text findings corrected here (34k).

## Full reviews (reference)

Round 1 (sonnet), all approve-with-changes, every finding accepted:
- backend (40k, 103 s): assert once-per-call and silence when free.
- lang:rust (42k, 114 s): `writeln!` not `eprintln!`; closure cannot borrow
  `drive`; assert the line exactly once.
- unix (32k, 39 s), architect (33k, 115 s): `writeln!`; announce after 250 ms.
- tui (35k, 56 s): announce after a threshold; `writeln!`.
- po (28k, 23 s): reproduce the race with a delay; state the wait-window limit.

Round 2: backend approve-with-changes (29k, 24 s), two low, carried into
implementation: redraw the picture's 10th try; the threshold is checked by
reading the diff.

Codex (gpt, high): approve-with-changes, one medium, carried into
implementation: run the 20 loaded runs under `scripts/under-load.sh`.

decided-by: agent (ADR-0080): the body grew x1.33, accepted for the stderr
panic, the threshold and the verification steps.

<!-- panel: repos=relais adds= reviewers=architect,backend,lang:rust,po,tui,unix body-sha=b381c79adf44 -->
