---
status: done
branch: prog/fleet-orchestrator/lilac-porch-the-stranded-merge-step-can-start-greengate-ship
repos: [greenlift]
adrs: []
ticket: relais:fleet-orchestrator/lilac-porch-the-stranded-merge-step-can-start-greengate-ship
plan-id: p-01MB4C0QMDAY7AD6SYHPB2654S
---
# The stranded merge step re-checks the signal before `greengate ship`

## Review panel

👉 **Decide:** none — approve if one more `should_stop` check before `ship` is enough.
📍 greenlift · 1 phase · 274 words · next: implement Phase 1. Panel: backend, lang:rust (sonnet-5-6).
**Changed by review:** `in_flight` stays and is asserted; stop file scoped to tick-run passes; doc comment.
**Verdicts:** round 1: tui approve, backend/rust/unix approve-with-changes; round 2 as below; codex: skipped; 0 carried; words 217 → 274 (×1.26).

## Picture

```
merge step: still_free -> fetch_base (read) -> merge-base (read)
                                   |  signal lands here
                                   v
                     should_stop()? -> Halt::Interrupted (no ship)
                                   else greengate ship <n>
```

The picture shows the one new check, between the reads and the ship.

## Goal

A SIGINT/SIGTERM, or in a tick-run pass a stop file, that arrives after the stranded pass's merge
step finished its origin reads starts no `greengate ship`, which would run to
its end. The step defers to the next pass, as the drive's ship step does.

## Non-goals

- Other stranded steps (push, land, rerun) and the drive's own ship step.

## Code review

- greenlift: backend, lang:rust, unix (tui left out: no output change)

## Stock option

none, because the change adds no script, service or dependency.

## Behaviour

`act::merge` takes the pass's `should_stop` and asks it once more right before
`greengate ship`. A true answer returns `Halt::Interrupted`, which the pass
reads as `Outcome::Deferred`: no failure is recorded and no event is emitted.
The pull request stays in flight (`in_flight`, stored before the step), so the
next pass takes it first.

## Phases

- [x] Phase 1 — the re-check, its test, and the `Halt::Interrupted` doc comment
  (a stop or signal ended the step, during a read of origin or before `ship`):
  `crates/greenlift-programme/src/programme/stranded/act.rs`,
  `crates/greenlift-programme/src/programme/stranded/pass.rs`,
  `crates/greenlift-programme/src/programme/stranded/pass/tests.rs`

## Verification

- Phase 1: a pass whose `should_stop` turns true only after the merge step's
  `git fetch origin` → the branch is `Deferred`, no `greengate ship` call, no
  event, and the ledger's `in_flight` still names the pull request. `cargo test -p greenlift-programme stranded` passes.

## Full reviews (reference)

Round 1: backend (43k/34 s), lang:rust (38k/42 s), unix (50k/43 s) approve-with-changes; tui approve (33k/18 s). Findings applied: `in_flight` stays and is asserted, doc comment, stop-file scope, tui reason. Rejected: unix#3 (merge-base via `read`) as a separate window, left out of scope; backend#3 answered by the reason. Round 2: backend approve, lang:rust approve.

<!-- panel: repos=greenlift adds= reviewers=backend,lang:rust,tui,unix body-sha=49b02feb3554 -->
