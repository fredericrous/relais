---
status: done
branch: prog/fleet-orchestrator/true-pirate-the-sigint-listing-test-holds-when-it-stalls-pas
repos: [relais]
ticket: relais:fleet-orchestrator/true-pirate-the-sigint-listing-test-holds-when-it-stalls-pas
plan-id: p-01MB56ZM3ZFRZWK34AYKE6CYAT
---
# The SIGINT listing test outlasts a stall

## Review panel
📍 relais · 1 phase · 578 words · next: implement Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 2 approve, 2 approve-with-changes; 1 carried; words 470 → 578 (×1.23).
👉 **Decide:** none — approve if reading the list from a FIFO is an acceptable stand-in for a failed write.
**Changed by review:** mutation evidence in CI; two more hand mutations; exit 1 asserted for the held lock.
📄 Full reviews: [reviews](2026-12-31-sigint-listing-test-outlasts-stall.reviews.md); codex (gpt-6-astra): 1 medium, carried.

## Picture

```
fake git (origins read): repos.json becomes a FIFO
drive: signal check -> update(): lock -> open FIFO, blocks
test:  sees the reader -> renames a plain "not json" file over it
       -> SIGINT -> writes "not json" to the FIFO, closes
drive: "repositories not listed: ...repos.json: ..." -> exit 130
```

The drive stays blocked past its signal check until the test writes, so a
stall of the test process, however long, changes no step of the order.

## Goal

`a_list_that_cannot_be_written_is_still_said_under_sigint` passes however
long the test process stalls between seeing the drive blocked and sending SIGINT (rule
`tests.holds-under-load`).

## Non-goals

No product change: the 2 s lock wait, its line, its error and the signal
handling stay as they are, and no test-only setting is added. No release
note: nothing a person sees changes.

## Code review
- relais: backend, lang:rust (unix and tui left out: test code only, no change to a command's behaviour or output)

## Behaviour

Two tests replace the one:

1. `a_list_that_cannot_be_written_is_still_said_under_sigint`: the fake git
   that answers the origins read first makes `repos.json` a FIFO.
   The signal check follows that read, and `Repos::update` then blocks
   opening the FIFO. The test opens its write end with `O_NONBLOCK`, which
   fails with `ENXIO` until a reader is there: success proves the drive is
   past the check. It then renames a plain file holding `not json` over the
   path, sends SIGINT, writes the same text to the FIFO and closes. The plain
   file is there because the drive reads the list again later, and that open
   would wait for a writer that is gone (seen in a prototype: the drive hung).
   The test's open releases the drive's `open`, so SIGINT normally finds it in
   `read`; it also covers the narrow case where `open` is interrupted and
   tried again.
   It expects exit 130 and `repositories not listed: ` naming `repos.json`.
2. `a_held_list_lock_is_said_once`: the lock is held for the whole drive and
   no signal is sent. It keeps what the first test held about the lock: the
   `in use; waiting up to 2 s` line once, then `stayed held`, both on stderr, and exit 1. No step of it
   depends on the test's speed.

Not chosen: a debug-only setting that lengthens the 2 s wait. It puts test
code in the product, and any number of seconds only moves the race.

## Phases

- [x] Phase 1 — the two tests: `crates/greenlift/tests/programme_drive.rs`.

## Verification

- A temporary 3 s, then 20 s, sleep just before SIGINT: the new test passes
  both; the old one fails at 20 s (at 3 s the drive is still running after
  the wait, so it can pass).
- With the `eprintln!` of `repositories not listed` removed for a moment,
  both tests fail.
- With that line printed only when `interrupt::pending()` is `None`, for a
  moment: the first test fails and the second passes.
- With the signal check after the origins read in `Repos::refresh` forced to
  `if true` for a moment, the first test fails: the FIFO is reached only past
  that check.
- 20 runs in a row of both under `scripts/under-load.sh 12`: 20 passes.
- `mutants.yaml` dispatched on the branch over `crates/greenlift-programme/src/programme/repos.rs` and
  `crates/greenlift/src/cli/programme/repos.rs`, with the old test as a manifest `test` entry:
  `verdict` is `exit=0`, and the pull request quotes the summary.
- `cargo test -p greenlift --test programme_drive` and
  `cargo clippy --workspace --all-targets -- -D warnings`: exit 0.

## Verification results

- 3 s and 20 s stall before SIGINT: the new test passes both. The old test
  passed at 3 s and failed at 20 s (exit 1, the wait long over).
- `repositories not listed` line removed: both tests fail. Printed only with
  no signal pending: the first fails, the second passes.
- Signal check after the origins read forced to true: the first test fails, on
  its message; a later reader (`removed repositories not listed`) opens the
  FIFO instead, so the assertion, not the wait, is what tells them apart.
- Lock retry loop made 1000 times longer: the held-lock test fails at its 60 s
  bound and no drive is left running.
- 20 of 20 under `scripts/under-load.sh 12`, load 35.
- On the final code (6ae8c83fdc before the rebase): `cargo test -p greenlift
  --test programme_drive` 127 passed; `cargo clippy --workspace --all-targets
  -- -D warnings` exit 0.
- `python3 scripts/test_mutants_check.py`: 33 passed; its gate accepts this
  branch's diff with the old test in the manifest.
- `mutants.yaml` can only run on a pushed branch: it is a check before the
  merge, and the pull request quotes its summary.

## Decision log

- 2026-12-31: a SIGINT that lands during the lock wait itself is no longer
  tested. The wait does not look at signals, and a held lock and an unreadable
  list reach the same line; a test of it would race the 2 s again.
- 2026-12-31: scope grew by `scripts/mutants_check.py` and its test. The first
  `mutants.yaml` run refused the manifest: the checker did not know a test
  binary at `crates/<pkg>/tests/x.rs`, so no test of `programme_drive.rs`
  could be checked, and the evidence this plan asks for was out of reach.

## Implementation review

- implementation-review (opus): approve-with-changes; write errors other than
  `EPIPE` now fail the test; results and status recorded here (97k, 31 s).
- backend: approve (63k, 44 s). lang:rust: approve-with-changes, the same
  write error, fixed (58k, 28 s).
- Delta: implementation-review approve-with-changes, plan text only, done in
  this commit (25k, 16 s); lang:rust approve (13k, 7 s).
- After the rebase, all three approve. Checker fix: implementation-review
  approve (46k), backend approve-with-changes (28k). One low, deliberate: the
  checker matches names without their package, as before; left to a ticket.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=0d375fe3bb58 -->
