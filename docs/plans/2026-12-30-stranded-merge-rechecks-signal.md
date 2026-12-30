---
status: active
branch: prog/fleet-orchestrator/lilac-porch-the-stranded-merge-step-can-start-greengate-ship
repos: [greenlift]
adrs: []
ticket: relais:fleet-orchestrator/lilac-porch-the-stranded-merge-step-can-start-greengate-ship
---
# The stranded merge step re-checks the signal before `greengate ship`

## Picture

```
merge step: still_free -> fetch_base (read) -> merge-base (read)
                                   |  signal lands here
                                   v
                     should_stop()? -> Halt::Interrupted (no ship)
                                   else greengate ship <n>
```

## Goal

A stop file or a SIGINT/SIGTERM that arrives after the stranded pass's merge
step finished its origin reads starts no `greengate ship`, which would run to
its end. The step defers to the next pass, as the drive's ship step does.

## Non-goals

- Other stranded steps (push, land, rerun) and the drive's own ship step.

## Code review

- greenlift: backend, lang:rust, unix

## Stock option

none, because the change adds no script, service or dependency.

## Behaviour

`act::merge` takes the pass's `should_stop` and asks it once more right before
`greengate ship`. A true answer returns `Halt::Interrupted`, which the pass
reads as `Outcome::Deferred`: nothing is recorded and no event is emitted.

## Phases

- [ ] Phase 1 — the re-check and its test:
  `crates/greenlift-programme/src/programme/stranded/act.rs`,
  `crates/greenlift-programme/src/programme/stranded/pass.rs`,
  `crates/greenlift-programme/src/programme/stranded/pass/tests.rs`

## Verification

- Phase 1: a pass whose `should_stop` turns true only after the merge step's
  `git fetch origin` → the branch is `Deferred`, no `greengate ship` call, no
  event. `cargo test -p greenlift-programme stranded` passes.
