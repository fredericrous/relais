---
status: done
branch: prog/follow-ups/f45-slot-wait-heartbeat-and-prejoin-row
repos: [relais]
adrs: [ADR-0015]
ticket: relais:follow-ups/f45-slot-wait-heartbeat-and-prejoin-row
plan-id: p-01M9F4GEFC41ZSJTA63ZTNTC7W
---
# Slot wait: heartbeat warning and pre-join row

## Review panel

👉 **Decide:** none — approve if a failed queued beat warns once per wait and the pre-join wait gets its journal row.

📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex: not run (ticket session).

**Changed by review:** two warning texts naming `relais doctor`; `writeln!` not `eprintln!`; a heartbeat switch on `Recording`, events checked in the cancel test.

**Verdicts:** round 1 4 approve-with-changes; round 2 tui approve, 3 approve-with-changes; 6 carried; words 648 → 855 (×1.32, fixes to unverifiable checks and wrong statements); remove 0, merge 0.

📄 Full reviews: [2026-12-10-slot-wait-heartbeat-prejoin-row.reviews.md](2026-12-10-slot-wait-heartbeat-prejoin-row.reviews.md)

## Picture

```
 slots::take  (one host-slot wait)
   |
   +-- pause, each poll -> gate.heartbeat(lease)
   |                        Ok(known)      : nothing
   |                        Err or !known  : 1st time this wait ->
   |                                       EnvironmentWarning
   |                                   host_slot_wait_heartbeat_failed
   |
   +-- lock fails before joining (Halt::Unusable)
          host_slots_off (as today)
          + waits.jsonl row: deferred, end io_error   <- new
          -> Ok(None), command runs unqueued (as today)
```

The picture shows the two signals the wait gains: a warning once per wait
when the lease beat fails, and a journal row for the pre-join failure.

## Goal

While a verification waits for a host slot, a lease heartbeat that fails is
dropped silently, and a lock that fails before the line is joined leaves no
row in the wait journal. Make both visible: one `EnvironmentWarning` per wait
for a failed beat, and one `deferred` row ending `io_error` for the pre-join
failure, so the day-14 wait percentiles count that wait.

## Non-goals

- No change to `Admitted::keep_alive` (the heartbeat while the check runs):
  its loop beats again, and the ticket is about the queued wait only.
- No change to what the wait does on a failed beat: it keeps waiting. The
  next poll beats again; a revoked lease is the coordinator's to end.
- No change to the pre-join behaviour itself: the host slots still turn off
  once and the command still runs unqueued (`Ok(None)`).
- No change in greengate's `greenharness-slots` crate or its journal schema.

## Code review

- relais: backend, lang:rust (unix, tui left out: no flag or command-line output change beyond one stderr warning line of the existing shape)

## Behaviour

In `crates/greenlift-verify/src/verify/heavy.rs`, `mod slots`, `take`:

1. **Failed beat.** The pause closure reads `gate.heartbeat(lease)`. A beat
   fails when it returns `Err(e)`, or `Ok` with `known: false` (the
   coordinator no longer knows the lease: it revoked it or restarted). The
   first failed beat of a wait emits one `Event::EnvironmentWarning` with
   `what: "host_slot_wait_heartbeat_failed"`, and the same detail on stderr
   as `relais: host_slot_wait_heartbeat_failed: <detail>`, the shape
   `host_slots_off` uses, written with `let _ = writeln!(std::io::stderr(), …)`
   and not `eprintln!` (which panics on a failed stderr write, EPIPE included,
   and would end the wait with no journal row). The detail names the lease and the cause:
   "lease <id> heartbeat failed: <error>; still queued; run `relais doctor`"
   when the beat is an `Err`, and "lease <id> unknown to the coordinator
   (revoked or restarted); still queued; run `relais doctor`" when it answers
   `known: false`. Later failed beats of the same wait say nothing:
   a coordinator that stays unreachable would otherwise write one line per
   poll. The wait itself is unchanged.
2. **Pre-join row.** On `Err(Ended::Caller(Halt::Unusable))` (a lock that
   failed before the line was joined), `take` writes
   `record(waited_ms, "deferred", Some(WaitEnd::IoError))` before it returns
   `Ok(None)`. `Waiter::new_in_on` failing (no ticket could be made) still
   writes no row: no wait began. `host_slots_off` is said once but does not stop later `take` calls, so each heavy command of the run writes its own row of about 0 ms; percentile readers filter on `end: io_error`.

`deferred` is the journal's word for a wait that did not end in a grant; the
command then runs unqueued, as before, and the `io_error` end tells that row
apart from a stall or a ceiling, not from a poll failure after joining (`LineEnd::PollFailed` writes the same end); the warning in `events.jsonl` tells those two apart.

## Phases

- [x] Phase 1 — warn once per wait on a failed beat, record the pre-join
  wait, a test each: `crates/greenlift-verify/src/verify/heavy.rs`,
  `crates/greenlift-verify/src/verify/heavy/tests.rs`,
  `changes/f45-slot-wait-heartbeat-and-prejoin-row.md`,
  `docs/programmes/follow-ups/f45-slot-wait-heartbeat-and-prejoin-row.md`

## Decision log

- 2026-12-10 — both changes land (the ticket's first answer), because each is
  a signal lost today with no cost to keep: one line per wait, one row per
  pre-join failure. `known: false` counts as a failed beat too, because the
  ticket's case, a lease the coordinator already revoked, is answered that
  way and not as an `Err` (`HeartbeatStatus`, greenlift-admission).
- 2026-12-10 — a beat answering `cancelled: true` during the queued wait
  stays unread: out of this ticket's scope, as today.
- 2026-12-10 — carried from round 2 into the code: the texts are shortened
  to "lease <id> heartbeat failed: <error>; still queued; run `relais
  doctor`" and "lease <id> unknown to the coordinator (revoked or
  restarted); still queued; run `relais doctor`" (tui#3, #5);
  `host_slots_off` also writes with `let _ = writeln!` (unix#3, backend#8);
  the test switch answers after `self.note` (lang:rust#4, backend#5); unix
  runs as an extra code-review profile at the close (backend#7).
- 2026-12-10 — `crates/greenlift-verify/Cargo.toml` gains the dev-dependency
  `greenlift-core` with `testing`, as every sibling crate has, because the
  pre-commit clippy builds this crate's tests alone (`-p`) and failed on
  `test_support` (23 errors, none from this change); the crate cut left it
  out. A file outside the plan's list, recorded here.

## Verification

- Phase 1: `Recording` gains a heartbeat switch (a field set by a
  constructor shaped like `refusing_bind`) that answers
  `Err(GateError::Unavailable)`, or `Ok(HeartbeatStatus { known: false,
  cancelled: false })`, instead of calling `inner`. Each case: queued behind
  another holder for three pauses then cancelled, `events` set with
  `Events::for_run_on` to a scratch dir → `events.jsonl` holds exactly one
  `host_slot_wait_heartbeat_failed` warning naming the lease, the wait ends
  `LeaseStop::Cancelled`, and the gate logged 3 heartbeats (the wait is
  unchanged); the stderr line is not captured, so the check is events-only
  → observed: `a_failed_beat_while_queued_for_a_host_slot_is_said_once_per_wait`
  passes for both cases (one warning with the lease, the cause and `run
  relais doctor`; `Cancelled`; 3 heartbeats)
- Phase 1: `a_cancel_while_queued_for_a_host_slot_ends_the_wait_and_leaves_the_line`
  (heartbeat succeeds), with `events` set with `Events::for_run_on` to a
  scratch dir → zero `host_slot_wait_heartbeat_failed` lines → observed:
  passes, 3 heartbeats; no event at all is emitted, so no `events.jsonl` is
  written, which the test accepts as the pass (the failed-beat test proves
  the same wiring writes it)
- Phase 1: `a_lock_that_fails_before_joining_turns_the_host_slots_off_once`
  → `waits.jsonl` holds one `relais` row with `"outcome":"deferred"` and
  `"end":"io_error"` → observed: passes, exactly one such row
- Phase 1: `cargo test -p greenlift-verify verify::heavy` → the two new cases run and pass, and no existing assertion was changed except the cancel test's added events check and the pre-join test's added journal check → observed: 74 passed, 0 failed with plain `cargo test -p greenlift-verify` after the dev-dependency; `cargo clippy -p greenlift-verify --all-targets -- -D warnings` clean

## Implementation review

- implementation-review (opus): approve-with-changes → delta approve; fixed same-line `let _` reasons (blocking), plain `-p` rerun, Behaviour texts, vacuous events check; 68k, 104 s + 18 s.
- lang:rust (sonnet): approve-with-changes → delta approve; one heartbeat call, comment wording, events check fixed; 66k, 37 s + 11 s.
- backend (sonnet): approve; events-check low fixed with the others; 46k, 37 s.
- unix (sonnet, extra profile per backend#7): approve; changelog note narrowed to the in-wait lines; 36k, 35 s.
- deliberate: the dropped later beat keeps its reason in the comment above the call (implementation-review delta low #5).

## Outcome

Shipped: one `host_slot_wait_heartbeat_failed` warning per wait on an `Err` or `known: false` beat, and a `deferred`/`io_error` journal row for a pre-join lock failure; greenlift-verify now declares the `testing` feature its tests use. Surprise: the pre-commit clippy builds the crate alone, and that had been broken since the crate cut.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=d59e3d610a67 -->
