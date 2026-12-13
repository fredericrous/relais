+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = []
repos = ["relais", "greengate"]
+++
# What relais does with heavy local work when host slots are off

## Question

relais's coordinator keeps a `HeavyLocal` token class. With host slots on it
duplicates greengate's slot queue; with slots off (`hostSlots 0`, relais's
`CoordinatorOnly`) it is the only queue heavy local work has. Can the
`HeavyLocal` path collapse into the slot queue, and what should slots-off
mean for relais then: no queue at all, or a queue relais keeps?

## Look at

- relais `crates/relais/src/admission/mod.rs` (`admit`, `admissible`,
  `drain`, the `HeavyLocal` class) and `verify/heavy.rs` (`HostSlotsOff`).
- amont `adr/0014-every-heavy-job-shares-one-queue.md` (`0` turns slots
  off) and `docs/host-slots.md`.
- [t03](t03-slot-overlap.md)'s Resolution, its first table row.

## Answer looks like

One decision: what relais does with heavy local work when slots are off,
and whether the `HeavyLocal` token class is removed. If it is removed, the
lines it takes from `admission`, and whether this lands before the
`admission` crate is cut (t02 row 3).

## Resolution

Closed 2026-11-29 with the person, after a read-only Opus review at
`origin/main` `ca40baa2b`.

**Decision: the `HeavyLocal` count cap is removed, and slots off means no
queue.** With slots on, greengate's slot queue is the only cap on heavy local
work; with `hostSlots 0` the operator has chosen no host queue, the same
meaning `0` has in greengate (ADR-0014).

Checked facts (file:line at that sha):
- Slots on, relais's heavy verification already takes its slot through
  `greenharness-slots` (`verify/heavy.rs:1174`, holder `"relais"`), so two
  sessions starting tests together already serialise there. The coordinator's
  `HeavyLocal` cap made each command wait twice (`heavy.rs:1100-1186`) and
  gave back a kept slot when it queued (`heavy.rs:1146-1152`).
- The cap is about 13 lines in `admission/mod.rs` (`:1889-1901`, and
  `HeavyLocal` leaves the capped group at `:133`) and about 40 in
  `verify/heavy.rs` (`Placement::CoordinatorOnly`, `host_share`, the cap check
  at `:1056-1061`).
- The disk reservation and lease liveness ride on the `HeavyLocal` request:
  the request stays, only its count cap goes.

**Open cost the person accepted:** slots are also off without anyone choosing
it (a non-unix platform, or an unsafe `/tmp/greenharness-slots-<uid>`,
`heavy.rs:1541-1548`). relais then only warns and runs heavy work unqueued.
The Opus review recommended keeping a small relais cap for that involuntary
case (about 5 lines); the person chose the plain collapse. A story should make
the unsafe-directory case loud (a doctor finding or a refusal) rather than a
one-line warning.

**Amends ADR-0014 lines 77-78** ("relais's own coordinator cap stays"): that
line needs a decision-record change in the greengate corpus before the
removal lands.

**Order:** this lands before the `admission` crate is cut (t02 row 3), so the
crate does not carry the cap across.

Not verified: whether relais ships on Windows; the real double-wait cost
(`waits.jsonl` was not read).
