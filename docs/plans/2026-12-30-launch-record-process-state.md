---
status: done
ticket: relais:fleet-orchestrator/close-gander-a-launch-record-maps-to-a-process-state-in-its-o
branch: prog/fleet-orchestrator/close-gander-a-launch-record-maps-to-a-process-state-in-its-o
repos: [relais]
adrs: [ADR-0122]
plan-id: p-01MB29459YZG4NAKRTZGG5P7T2
---
# A launch record maps to a process state in its own function

## Review panel

📍 relais · 1 phase · 282 words · next: implement phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex (high).
**Verdicts:** 4 approve; 0 carried; words 257 → 282 (×1.10).
none — approve if a pure extraction with an injected-probe test is the whole ask.
**Changed by review:** the test sets `started` to `Some` and checks each probe's arguments; clippy runs with CI flags.

## Picture

```
command() --process: |r| process_of(r, same_process, has_tty)--> fence()

process_of(record, alive, tty):
  pid None, or !alive(pid, started)  -> Gone
  tty(pid) None                      -> Unreadable
  tty(pid) Some(b)                   -> Terminal(b)
```

`command` hands `fence` the extracted function with the real probes; a test
hands it fakes, so each arm is reached without a live process.

## Goal

From jade-grouse (PR #1634, plan `2026-12-29-lapsed-lease-takeover.md`): the
mapping from a launch record to a `Process` sits inline in a closure in
`command` (`crates/greenlift/src/cli/native/lease_fence.rs`, lines 182–189),
so no test reaches it. It becomes its own function with a unit test.

## Phases

- **Phase 1** (`crates/greenlift/src/cli/native/lease_fence.rs`): add
  `fn process_of(record, alive: impl Fn(u32, Option<&str>) -> bool, tty:
  impl Fn(u32) -> Option<bool>) -> Process` holding the closure's body, with
  the two probes passed in; `command` passes
  `greenlift_core::procs::same_process` and `session_state::has_tty`. A test
  `a_record_maps_to_its_process_state` covers the four arms: no pid, a pid
  that is another process now, an unreadable terminal, and a terminal read
  as true and as false; it also checks `alive` gets the record's pid and
  `started` (the test sets `started` to `Some`, since the `record()` helper
  leaves it `None`) and `tty` gets the same pid.
  Behaviour does not change.

## Verification

`cargo test -p greenlift --bin greenlift lease_fence` (expected: all pass,
the new test included), `cargo fmt --check`, `cargo clippy -p greenlift --all-targets -- -D warnings`.
A temporary mutation (Unreadable for a `None` tty swapped to `Gone`) makes the
new test fail; restored.

## Non-goals

No change to `fence`, to the exit codes or to how a pid is checked.

## Code review
- relais: none — a pure extraction in one file; implementation-review covers it

## Outcome

- `cargo test -p greenlift --bin greenlift lease_fence`: 6 passed, 0 failed, `a_record_maps_to_its_process_state ... ok`.
- Mutation `None` tty to `Gone`: exit 101; mutation `alive(pid, None)`: exit 101; both restored.
- `cargo fmt --check`: exit 0. `cargo clippy -p greenlift --all-targets -- -D warnings`: exit 0.

## Full reviews (reference)

Round 1: backend approve-with-changes (1 medium: `started` must be `Some` in the test; 1 low: clippy CI flags; 22k, 18 s), lang:rust approve-with-changes (same two; 27k, 23 s), tui approve (18k, 9 s), unix approve-with-changes (1 low: clippy flags; 20k, 14 s).
Round 2: 4 approve (19-27k, 4-5 s), all findings resolved.
codex (high effort): approve, no additional findings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=b235285870f8 -->
