---
status: open
branch: prog/fleet-orchestrator/unbent-cradle-a-second-ctrl-c-within-the-1-s-grace-leaves-a-si
repos: [greenlift]
adrs: []
ticket: relais:fleet-orchestrator/unbent-cradle-a-second-ctrl-c-within-the-1-s-grace-leaves-a-si
---
# A second interrupt kills the read at once

## Goal

A second Ctrl-C within the 1 s SIGTERM grace of a cancelled git read sends the
SIGKILL at once, so a `git` that ignores SIGTERM never outlives the drive.

## Non-goals

- The grace length, and reads that are not `run_read_with_timeout`.

## Code review

- greenlift: backend, lang:rust, unix

## Stock option

none: no script or service; the signal handler of `procs::interrupt` changes.

## Behaviour

- `interrupt::defer` keeps its handler armed (no `SA_RESETHAND`) and counts
  signals. A second signal kills the process as before (default action, raised
  again) unless a `reading()` guard is alive; then it is only counted.
- `run_read_with_timeout` holds that guard; `terminate_and_wait` ends its grace
  when `second_asked()`, so the SIGKILL of the group follows at once.

## Phases

- [ ] Phase 1 — handler, guard, grace, test, change note:
  `crates/greenlift-core/src/procs.rs`,
  `crates/greenlift/tests/programme_drive.rs`,
  `changes/second-interrupt-kills-the-read.md`

## Verification

- Phase 1, red first: the drive's lossless fetch hangs in a fake `git` that
  ignores SIGTERM; two SIGINTs 100 ms apart → on the unchanged code the hung
  `git` is still running after the drive exits; after, none is.
- The existing signalled-tick and drive tests still pass.
