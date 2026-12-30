---
status: done
branch: prog/fleet-orchestrator/wiry-plaza-programme-reap-run-by-hand-defers-no-signal-and
repos: [relais]
ticket: relais:fleet-orchestrator/wiry-plaza-programme-reap-run-by-hand-defers-no-signal-and
plan-id: p-01MB4E0TND2NN086KG25QA7JVY
---

# A hand-run `programme reap` defers SIGINT and SIGTERM

## Review panel

📍 greenlift · 6 phases · 4 merge candidates · 583 words · next: implement Phase 1. Panel: backend (sonnet-5-6).
**Verdicts:** 1 approve-with-changes; 4 carried; words 449 → 583 (×1.30).
👉 **Decide:** none (ticket run); approve if one re-check before a removal is worth sharing with the drive's reap.
**Changed by review:** no removal starts after a signal; one "partial report" line; `--all` stops between maps.
Also: lang:rust, tui, unix (sonnet) and codex (high); growth past ×1.25 fixes wrong or unmet statements.
📄 Full reviews: [sidecar](2026-12-30-reap-by-hand-defers-signals.reviews.md)

## Picture

```
  Ctrl-C ─► programme reap ─► signal recorded   (was: process dies)
              │
              ├─ git fetch origin ──────► ended, git gone
              ├─ removal not journaled ─► "deferred"
              ├─ removal journaled ─────► finished
              └─ maps left ─────────────► not looked at, exit 130 / 143
```

A first signal stops reads and new removals; a committed removal finishes.

## Goal

Map Destination: every programme drives itself; the ticket (no `serves`, no
`invariant`) closes a gap left by primal-kelp: a hand-run reap dies on Ctrl-C
and leaves its `git fetch origin` running with its locks. Done when a test
signals a hand-run reap during a hung fetch and it exits 130 or 143 within 5 s
with nothing left running.

## Phases

### Phase 1: defer in the subcommand

- `crates/greenlift/src/cli/programme/reap.rs`: `reap_command` calls the
  existing `defer_signals` before `reap_with`. `reap_with` is unchanged: the
  tick calls it and already defers. The fetch already goes through
  `Runner::read`, and the launches probe already takes the interrupt flag, so
  both stop their child once the signal is only recorded.
- `crates/greenlift/src/cli/programme/reap.rs`: the map loop breaks when a signal is pending,
  so maps left are neither loaded nor reported as failures; `list_maps` stops
  too, and a `map.load` cut by the signal breaks instead of printing a failure.
  After the loop, any pending signal prints one stderr line saying the report is
  partial (named slug, last map and a cut launches probe included). The exit
  code is the existing `signal_outcome`.
- `crates/greenlift-programme/src/programme/reap.rs`: `remove_recorded` asks
  its caller's `interrupted` after its `rev-parse HEAD`, right before the first
  removal journal write, and answers `Deferred` with nothing written. That
  write commits the removal, which then finishes. Unit test: the signal lands
  during that last read. `reap/lossless.rs` passes its own `interrupted`.
- `crates/greenlift/src/cli/mod.rs`: the `Reap` help names exits 130 and 143.
- `crates/greenlift/tests/programme_drive.rs`: one test per signal, one naming
  the programme and one `--all` with a second map, over a fake `git` that hangs
  on `fetch origin`. Both assert the partial-report line; `--all` asserts no
  output for the second map. A removal test signals the whole
  process group while a fake `git worktree remove` waits.
- `changes/ctrl-c-hand-run-reap.md` and the `programme reap` line of
  `features/work-programme-tickets.md`.

## Behaviour

- First signal during the fetch: git ends, the map's closed worktrees are
  printed `kept …: deferred to the next pass`, exit 130 / 143.
- During `git worktree remove`: the removal finishes (git runs in its own
  process group, so a terminal Ctrl-C does not reach it), then exit 130 / 143.
- During a short read probe (`lsof`, `git status`; 20 s wall): it finishes (the size
  walk has no wall) and no removal starts afterwards.
- The first signal is acknowledged on stderr at once, from a thread of
  `reap_command` (`cli.signals.ctrl-c-exits`).
- A repeat of the same signal kills at once (`SA_RESETHAND`, per signal), as for
  the drive; the other signal is only recorded. A removal's git runs on.

## Non-goals

- Making the reap's short probes cancellable (`RealProbes` would also need the
  removal split off; the drive's reap has the same bound).
- The second-signal behaviour within the 1 s grace (ticket unbent-cradle).
- `crates/greenlift-core/src/procs.rs`.

## Code review

- relais: lang:rust, unix (backend and tui left out: signal handling in one command, one new stderr line, and one interrupt check in the removal path both reaps share, covered by a unit test)

## Verification

| check | expected | actual |
|---|---|---|
| the two fetch tests without `defer_signals` | fail | both failed: no exit code, the reap died of the signal |
| listing test without the two listing arms | fail | failed |
| unit test without the check in `remove_recorded` | fail | failed |
| `cargo test -p greenlift --test programme_drive` | hung fetch or listing: exit 130 / 143 within 5 s, no hung `git` alive, one partial line; group SIGINT during a removal: acknowledged, removal finished, exit 130 | 124 passed, 0 failed |
| `cargo test -p greenlift-programme reap` | a signal during `rev-parse HEAD`: deferred, no journal line, worktree present | 71 passed, 0 failed |

## Features

- `cli:greenlift programme reap` (changed): SIGINT and SIGTERM end a read and
  exit 130 or 143.

## Implementation review

- implementation-review (opus): approve; round 1 six findings, then one, all fixed; 119k/110s, 47k/46s, 25k/21s.
- lang:rust (sonnet): approve; one low finding (test leak) fixed; 64k/52s, 27k/16s.
- unix (sonnet): approve; acknowledgement and closed-stderr findings fixed; 66k/47s, 25k/25s.

## Decision log

- 2026-12-30: defer in `reap_command`, not `reap_with` (the tick owns its own deferral).
- 2026-12-30: the acknowledgement thread rejected at plan review (tui#2) is
  added after all: two code reviewers cite `cli.signals.ctrl-c-exits`.

<!-- panel: repos=greenlift adds= reviewers=backend,lang:rust,tui,unix body-sha=f6b60479ddde -->
