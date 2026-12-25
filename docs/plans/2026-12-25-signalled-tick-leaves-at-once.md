---
status: done
branch: prog/fleet-orchestrator/t70-signalled-tick-leaves-at-once
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t70-signalled-tick-leaves-at-once
plan-id: p-01MAPC37J32HSYJVRZGZK24MHC
---
# A signalled tick leaves at once

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 1 phase, done. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit until 2026-12-26.
**Changed by review:** the hourly reap's probe too; a cut probe is not a failure; a held claim tested end to end.
**Verdicts:** 1 approve, 3 approve-with-changes; 4 carried into implementation; words 584 → 795 (×1.36, fixes only); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-25-signalled-tick-leaves-at-once.reviews.md)

## Picture

```
now     SIGTERM > tick records it > waits for its probe, up to 300 s > exit
after   SIGTERM > tick records it > kills the probe's group          > exit

claim, launch, release:  unchanged, a signal waits for them to end
```

What a signal does to a tick that waits for a child: before, and after.

## Goal

A Ctrl-C or SIGTERM sent to `relais programme tick` or `drive` while one of
its read probes runs ends the probe at once, so the command exits within a few
seconds instead of at the probe's 300 s wall. Steps that write a claim or start
a session still finish first.

## Non-goals

- The git processes a killed probe leaves behind: ticket t69 owns them. This
  change makes that kill happen on a signal too, not only at the wall.
- One module for every bounded run: follow-ups f288.
- The pass's in-process git reads: each has its own 30 s limit.

## Code review

- relais: backend, lang:rust, unix (tui left out: no layout change)

## Behaviour

1. The tick already records SIGINT and SIGTERM (`interrupt::defer`) and raises
   `interrupt::flag()`. The read probes (`launches`, `frontier`, `capacity`)
   now pass that flag to `run_with_timeout`, which looks at it every 20 ms at
   most and kills the probe's process group. The hourly reap's own `launches`
   probe (120 s wall) passes it too, and that reap then stops; the sweep after
   it does not start: both wait for the next due time.
2. A probe that a signal ended is not a failure of its map: no `drive failed:`
   or `next:` line. A map cut while being prepared is `skipped: interrupted` in
   `pass.log` and `skipped` in JSON. A `capacity` probe cut in the start walk
   leaves the reason `interrupted`, never `a start failed`, and its map still
   finishes, logged as a `pass`. No other map is prepared
   and nothing is started. A failure from before the signal is still reported.
3. `claim`, `launch` and `release` take no flag, as today: cut short, they would
   leave the claim in doubt. A signal waits for them, up to their wall (300 s);
   a second signal of the same kind kills relais, as today.
4. An interrupted pass does not record its remaining demand, and a demand probe
   the signal cuts adds no warning. The earlier, larger want goes stale by
   itself in 300 s.
5. The command exits with the signal's code, as today: 130 or 143, after
   `relais: interrupted; …` on stderr.

## Phases

- [x] Phase 1 — the `Relais` trait gets `probe` (default: `run_within` with
  `PROBE_WALL`, so the test fakes still see it; `SelfExec` passes the flag),
  which `ask` and `record_demand` call; the reap's probe; the tests; the
  release note; the ticket's Resolution:
  `crates/relais/src/cli/programme/drive.rs`,
  `crates/relais/src/cli/programme/drive/steps.rs`,
  `crates/relais/src/cli/programme/drive/start.rs`,
  `crates/relais/src/cli/programme/drive/prepare.rs`,
  `crates/relais/src/cli/programme/drive/eligible.rs`,
  `crates/relais/src/cli/programme/drive/queue.rs`,
  `crates/relais/src/cli/programme/drive/tick.rs`,
  `crates/relais/src/cli/programme/reap.rs`,
  `features/work-programme-tickets.md`,
  `crates/relais/tests/programme_drive.rs`,
  `changes/signalled-tick.md`,
  `docs/programmes/fleet-orchestrator/t70-signalled-tick-leaves-at-once.md`

## Features

- `work-programme-tickets`: a new Rule, what a signal does to a tick or a drive.

## Verification

The end-to-end tests run the real binary with scratch `HOME`, state and root,
and both signals reset to their default (a background run inherits SIGINT
ignored). A fake `git` on `PATH` reads its parent's arguments and hangs only
under the relais command a test names. It writes its pid to a marker, gives up
after 60 s, and the test kills it: it has its own process group (t69).

| Check | Expected | Observed |
| --- | --- | --- |
| `tick`, SIGTERM while `launches` hangs, before the fix | red: it waits for the probe | red: with the flag taken out, still running after 10 s, `frontier` and `capacity` too |
| the same after the fix; then SIGINT with `frontier`, SIGTERM with `capacity` | exit 143, 130, 143, each under 10 s; nothing launched; no `drive failed`, no `failed:` in `pass.log`; a second map is never probed | 143, 130, 143 after 126, 91 and 150 ms; the rest as expected |
| `drive`, SIGTERM while `claim` is held, then let go | still alive 2 s later; the claim ends, then is released; exit 143 | as expected; red when `claim` gets the flag |
| unit: a raised flag ends `run_bounded`'s child; without a flag it runs on | `Interrupted` well before the wall; its own exit code | green |
| unit: a fake records the method of each command | reads use `probe`; `claim`, `launch`, `release` use `run_within` | green |
| unit: a cut `capacity` in the walk; `record_demand` cut, and once interrupted | reason `interrupted`; no warning; no probe | green |
| `tick`, SIGTERM while the hourly reap's probe hangs | exit 143 under 10 s; no second map probed, no sweep | 143 after 122 ms; the rest as expected; red without the flag |
| unit: the reap's probe cut by the signal | no worktree reported as kept for a failed probe; `reap.log` says `interrupted, exit 143` | green, and seen end to end |

## Rollback

Revert the commit: no state or file format changes.

## Decision log

- 2026-12-25: a separate `probe` method, not a flag argument on `run_within`:
  the call site then says whether a signal may cut the command short.
- 2026-12-25: a cut probe is `skipped: interrupted`, not `failed` (tui over
  unix): the person's Ctrl-C is not a fault of the map.
- 2026-12-25: implemented by relais run run-66372eaec7b9c-4eb4 (sonnet), accepted on
  its first attempt; `eligible.rs` was added for the helper that recognises a cut probe.

## Outcome

A signalled tick or drive exits about 0.1 s after the signal while a probe
runs. One existing test changed: an interrupted pass no longer records its
demand after a launch.

## Implementation review

- implementation-review (opus): approve on the Delta; round 1's same-line reasons, red runs, suite-only row and feature Rule fixed (143k + 63k, 61 s + 49 s).
- backend: approve on the Delta; a cut reap is now `interrupted` in `reap.log` (94k + 27k, 76 s + 18 s).
- lang:rust: approve on the Delta; the type `CutBySignal` replaces a downcast on the I/O kind (72k + 21k, 59 s + 13 s).
- unix: approve on the Delta; the same reap finding (85k + 25k, 72 s + 13 s).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=143b5724b875 -->
