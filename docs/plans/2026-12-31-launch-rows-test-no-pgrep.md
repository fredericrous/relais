---
status: in-progress
branch: prog/follow-ups/murky-quill-repair-red-main-test-macos-15-intel-since-f39cee
repos: [relais]
adrs: []
ticket: relais:follow-ups/murky-quill-repair-red-main-test-macos-15-intel-since-f39cee
plan-id: p-01MB4YYM73MJHDV6X3RXXY6805
---
# Launch-rows test does not ask pgrep

## Review panel

👉 **Decide:** none — approve if a fixture pid that no process holds is the right way to keep the test off `pgrep`.
📍 relais · 1 phase · 425 words · next: Phase 1: commit, review, land. Panel: backend, lang:rust, tui, unix.
**Changed by review:** `u32::MAX - 7` instead of a spawned `true` (Windows leg); the done criterion reads this test's own `ok` line.
**Verdicts:** 4 approve; 0 carried; words 394 → 425 (×1.08).

## Picture

```
 t3 record, pid = None            t3 record, pid = u32::MAX - 7
   typed read   -> pgrep -f ...      typed read   -> pid dead -> Ended
   printed read -> pgrep -f ...      printed read -> pid dead -> Ended
   one past its 2 s budget:          no pgrep: both reads agree
   Running vs Ended -> red
```

Left, today: each read asks `pgrep`, and one slow answer splits them. Right,
after: t3's dead pid answers both reads, with no probe.

## Goal

`test (macos-15-intel)` on main fails in
`the_typed_launch_rows_are_the_rows_the_command_prints`
(`crates/greenlift/src/cli/programme/drive.rs`): runs 52863998205 (f39cee2cf)
and 52866702737. The test reads the launch rows twice, typed and printed, and
compares them. Its t3 record has no pid, so each read judges t3 by
`session_in_argv`, a `pgrep -f` with a 2 s budget whose failure reads as
running (`record::session_in_argv`). On the loaded Intel runner one read's
`pgrep` overran and saw t3 `Running`; the other got no match and saw it
`Ended`. The product rule is right: a failed probe must never release a
claim. The test is the flake.

## Phases

- [x] Phase 1 — t3 records a dead pid, and the ticket's Resolution:
  `crates/greenlift/src/cli/programme/drive.rs`,
  `docs/programmes/follow-ups/murky-quill-repair-red-main-test-macos-15-intel-since-f39cee.md`

## Change

- t3 records `u32::MAX - 7`, a pid no process can have (no child is spawned,
  so no `true` on `PATH` is needed on the Windows leg), so `pid_runs` answers
  `Some(false)` and neither read asks `pgrep`. t3 stays a cluster launch whose
  process is gone.
- The test also asserts `typed[2].state == Ended`, so the row the
  comparison covers is pinned, not only equal.

## Non-goals

- `pgrep_argv`'s budget, or reading `NoAnswer` as running: both are the
  safety rule of the claim release.
- The other Intel flakes seen in later runs (`a_pending_key_with_no_process_is_retried_once`,
  `quiet_watch::a_heartbeat_arrives_within_six_seconds`) and the ubuntu red
  (another ticket, hearty-pebble): listed as leftovers.

## Verification

- Red first: the old test fails exactly as on CI with a `pgrep` stub on
  `PATH` that exits 3 once, then 1 (`t3: Running` vs `Ended`, "gone before
  the session started").
- The new test passes with that stub, with a stub that always exits 3, and
  with the real `pgrep`.
- `cargo fmt --check`, `cargo clippy`, and the repository's push gates.
- Done when, in a main run after the merge, the `test (macos-15-intel)` log
  shows `the_typed_launch_rows_are_the_rows_the_command_prints ... ok`, and
  the job reads `conclusion: success` or each other red test has a named
  ticket.

## Code review

- relais: lang:rust (the others left out: a test-only fixture change, no behaviour, output or contract)

## Implementation review

- implementation-review: approve-with-changes, 2 low, both fixed: Phase 1
  ticked, observed results recorded below.
- code-review lang:rust: approve-with-changes, 1 low, fixed: the comment
  names `procs::same_process` and says why each platform reads the pid dead.

## Outcome

Observed before the push, on the rebased tree:

- Old test, `pgrep` stub exiting 3 once then 1: fails at the `typed ==
  printed` assertion with t3 `Running` against `Ended`, "gone before the
  session started", as on CI.
- New test, the same stub: passes, and a logging stub records 0 `pgrep`
  calls. With a stub that always exits 3: passes. With the real `pgrep`:
  passes.
- `cargo fmt --check` and `cargo clippy -p greenlift --tests -- -D warnings`:
  clean. The pre-commit gates passed on both commits.

## Full reviews (reference)

- Round 1: backend approve-with-changes (56k, 74 s): #1 Windows `true` spawn and pid reuse (rejected, taken as unix#1); #2 done criterion (accepted). lang:rust approve-with-changes (59k, 67 s): #1 Windows `true` (rejected, taken as unix#1); #2 done criterion (duplicate of backend#2). tui approve-with-changes (18k, 17 s): #1 done criterion (duplicate of backend#2). unix approve-with-changes (44k, 40 s): #1 record `u32::MAX - 7` instead of spawning `true` (accepted).
- Round 2: backend, lang:rust, tui, unix approve; no new findings.
- codex: not run (ticket session, test-only change).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=a51fdb8119e0 -->
