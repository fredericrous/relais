---
status: done
branch: prog/fleet-orchestrator/linen-brick-a-once-only-stderr-line-lost-to-a-closed-stderr
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/linen-brick-a-once-only-stderr-line-lost-to-a-closed-stderr
plan-id: p-01MBASQEZVC03NXC5ZS22PN3PN
---
# A lost once-only line is said again

## Review panel

👉 **Decide:** none — a swallowed line is said again; lines with a durable record stay as today.
📍 relais · 1 phase · 778 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Changed by review:** test seam on `Fleet`; `say_once` drops stale lines; fence lines declared out of scope.
**Verdicts:** 2 approve, 2 approve-with-changes; 1 carried; words 610 → 778 (×1.28).

## Picture

```
tick says a once-only line
        |
        v
   stderr write ----- ok -----> mark said      (quiet next tick)
        |
      failed (reader gone)
        |
        v
   no mark  ------------------> said next tick  (before: marked anyway)
```

The picture shows that the mark now follows the write, not the attempt.

## Goal

A once-only stderr line on the `programme tick` path counts as said only when
its write succeeded, so a line a gone reader swallowed is said again once
stderr is read. This reverses the `deliberate` note of the shy-walrus plan.

## Non-goals

- Marks that also gate a durable record. The line is not lost there, and a
  retry would write the record again every minute: the main-red guard's
  markers (`pass.log`), `skip_once` of a relay (the watch log), the
  `primary_unread` outage (`events.jsonl`), and the `capped.txt` and budget
  memo lines (the drive report and `events.jsonl`).
- `stranded`'s holds, which already record nothing when the line was lost.
- The lines `fence` says after it has stopped (or found ended, or may not
  signal) a session: its `.fenced-` marker gates the signal, so later passes
  stay quiet and a lost line is not said again.
- Any change to a line's text, to stdout or to an exit status.

## Code review
- relais: backend, lang:rust, unix (tui left out: no line a person reads changes)

## Behaviour

With stderr a pipe whose reader is gone, these marks are not written, and the
next run with stderr open says the line once, then stays quiet:

1. the budget warnings of the day (`warned` in the budget state);
2. the tick's note that the webhook file is absent (`absent_said`);
3. the root-session lines kept under `watch/roots/` (`would`, `unrunnable`,
   `relay-version`, `capped`): a line already marked stays marked;
4. the dead drivers the kill switch holds back (`skipped.txt`);
5. a refused report, and a lost lease with its `next:` line when no fence
   marker was left (the session is not on this node, or was not stopped).

With stderr open nothing changes. A stderr that is closed as a descriptor
(`2>&-`) reads as a successful write in Rust's standard library, so it counts
as said; the case handled is the reader that went away (EPIPE).

## Features

- `work-programme-tickets`: the closed-stderr rule now says which once-only lines are said again.

## Phases

- [x] Phase 1: failing tests first, then the change.
  - `crates/greenlift/src/cli/ctx.rs`: `try_say(line) -> bool`, true when the
    write succeeded; `say` calls it and drops the answer.
  - `crates/greenlift/src/cli/orchestrator.rs` (`daily_warnings`): `warned`
    takes today only when every warning line was written.
  - `crates/greenlift/src/cli/programme/notify/notifier.rs`: `absent_said`
    after a successful write.
  - `crates/greenlift/src/cli/programme/watch/roots.rs` (`say_once`): the
    marker holds those current lines that were already marked or were written
    now; a line no longer current is still dropped.
  - `crates/greenlift/src/cli/programme/watch.rs` (`skip_summary`):
    `skipped.txt` is left as it was when a write of the line was tried and
    failed; with no line to say it is updated as today.
  - `crates/greenlift/src/cli/programme/drive/fleet.rs`: `Fleet::say` and
    `say_drive` answer whether every line was written; `say_refused` and the
    lease-lost branch of `renew_lease` write their markers only then. Every line
    is attempted, even after one fails. A `#[cfg(test)]` switch on `Fleet` makes
    `say` report a failed write, since the unit tests cannot close stderr.
  - Tests in `crates/greenlift/tests/` and the fleet unit tests, and a
    fragment `changes/once-only-line-said-on-write.md`.

## Decision log

- 2027-01-02 — say again after a failed write, because a swallowed line that
  counts as said is never seen; the cost is one repeated attempt a tick while
  the reader is gone. decided-by: agent (ADR-0080)
- 2027-01-02 — held before the pull request: relais run run-664127d3066f4-1266c ended `budget_exhausted` in verification (`plugin-test` stamp). The branch holds the work; left: pull request, merge, the ticket's Resolution.
- 2027-01-02 — resumed: `sh scripts/plugin-test.sh` passes (682 of 682) and the change does not touch `claude-plugin/`; the ticket's tests pass on the rebased tree.
- 2027-01-02 — marks shared with a durable record keep today's behaviour,
  because the line is on record there. decided-by: agent (ADR-0080)

## Verification

- A `programme tick` with a bad budget variable and no webhook file, run once
  with stderr a pipe whose read end is dropped before the spawn (not `2>&-`),
  then once with it open: the second says the budget
  warning and the `notify:` line; a third says neither. Fails on old sources.
- The same three runs for a dead driver held by the kill switch
  (`skipped 1 dead driver(s)`), through `programme watch`.
- A `programme tick` with the kill switch on and one root session it would
  resume: with the reader gone, `watch/roots/would.txt` does not gain the line;
  the next run says it and marks it; a third is quiet. A line marked before the
  failed run is still in the file after it.
- Unit test: a fleet pass whose stderr write fails leaves no `refused-` and no
  `lease-lost-` marker, and the next pass says the line and writes it.
- `cargo clippy` for the greenlift crate, all targets, passes; the existing
  `programme_drive`, `programme_watch` and notify tests pass.

## Observed

2027-01-02, test and gate results in the task worktree:

- `cargo test -p greenlift --test programme_drive --test programme_watch`: expected all pass; 143 and 41 passed.
- `cargo test -p greenlift --bin greenlift -- cli::programme::drive::fleet cli::programme::notify cli::programme::watch cli::orchestrator`: 144 passed (fleet marker test included).
- Budget and `notify:` three ticks (`programme_drive`, `a_once_only_tick_line_lost_to_a_gone_reader_...`): fails with the old sources, passes with the new.
- `skipped 1 dead driver(s)` and the `would.txt` check, both through `programme watch --all --resume` (not `programme tick`, which runs that watch): both fail with the old sources, pass with the new.
- Same-day no-warning test: passes on old and new; it guards the new rule only.
- `cargo clippy` through the pre-commit gate: passed.

## Implementation review

- implementation-review (opus): approve-with-changes; test closures take an enum, reader-gone runs assert success, plan results recorded, feature rule updated.
- delta approve-with-changes and backend (sonnet) approve-with-changes: two feature-rule wording fixes; lang:rust, unix: approve.
- confirming delta (opus) approve-with-changes; deliberate: wording, after the delta: the feature rule omits that an already-ended session's fence line is not said again. backend delta: approve.
- deliberate: lang:rust's `Vec<bool>` in `daily_warnings` stays; it reads as the two questions it answers.
- deliberate: `try_say` answers `bool`, as the plan prescribes; the `io::Error` has no one to read it.

- resumed, on the rebased tree: implementation-review (opus) approve-with-changes, 3 low, applied (86k, 60 s); backend, lang:rust, unix (sonnet): approve.

## Full reviews (reference)

- backend (sonnet): round 1 approve-with-changes (5, applied or merged; 72k, 72 s); round 2 approve-with-changes (1 low, carried: the `would.txt` check needs two root sessions; 32k, 28 s).
- lang:rust (sonnet): round 1 approve-with-changes (3; 42k, 136 s); round 2 approve-with-changes (1 low, carried: the fleet test also asserts both the lease-lost notice and `next:` were attempted; 29k, 23 s).
- tui (sonnet): round 1 approve-with-changes (4; 44k, 43 s); round 2 approve (13k, 9 s).
- unix (sonnet): round 1 approve-with-changes (4; 64k, 46 s); round 2 approve (18k, 13 s).
- codex: approve-with-changes, 1 medium, carried: `warned` takes today only when at least one warning was attempted and every write succeeded; add a same-day test starting with no warnings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=625abb612b5a -->
