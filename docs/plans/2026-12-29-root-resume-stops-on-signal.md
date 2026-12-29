---
status: done
branch: prog/fleet-orchestrator/huge-pond-the-root-resume-loop-stops-on-a-signal
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/huge-pond-the-root-resume-loop-stops-on-a-signal
plan-id: p-01MB0ZWQPZTF42XSGV78M5ARJY
---
# Root resume stops on signal

## Review panel

👉 **Decide:** none — approve if stopping every start after the signal, not only the resumes, is right.
**Changed by review:** the herdr sweep is skipped too; the closing line is reworded; the next pass is tested.
📍 relais · 1 phase · 530 words · next: Phase 1: tests, then the guards. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Verdicts:** codex approve-with-changes (1 carried); 3 approve, 1 approve-with-changes; 2 carried; words 429 → 530 (×1.24).
📄 Full reviews: [reviews](2026-12-29-root-resume-stops-on-signal.reviews.md)

## Picture

```
 tick: root pass, signal during the first resume

 step                 today        after
 resume root A        finishes     finishes
 resume root B        starts       not started
 start relay/wait     starts       not started
 exit code            130 / 143    130 / 143
```

Only the starts after the signal change; the next tick takes them.

## Goal

A SIGINT or SIGTERM to `greenlift programme tick` while it resumes dead root
sessions stops the resumes after the one under way. Today
the loop in `watch/roots.rs` never looks at the signal, so every remaining
root session is still resumed, then the relay and wait runs start too.

## Non-goals

- Stopping a resume under way: it finishes, as a claim or launch does.
- A standalone `programme watch`: it does not defer signals, so it dies on one.
- The drive's own signal paths, tested by ticket `sober-vessel`.

## Code review
- relais: backend, lang:rust, unix (tui left out: no command or flag changes; one closing stderr line is reworded)

## Behaviour

- The pass asks for a pending signal before each root resume, and before each
  relay or wait run. Once one is pending it starts nothing more, and the
  herdr sweep (which can open the slots pane) is skipped.
- A session not reached keeps its resume ladder untouched: no stamp is
  written. A relay or wait not reached gets no attempt. The next tick takes
  both.
- What was started before the signal is still printed and logged, and the
  tick exits 130 or 143, as today.
- The tick's closing line reads `greenlift: interrupted; the drive did not
  run, and the next tick takes what the watch did not start`.

## Features

- `work-programme-tickets`: the signal Rule names the root resumes.

## Phases

- [x] Phase 1 — tests first, then the two checks:
  `crates/greenlift/tests/programme_watch.rs`,
  `crates/greenlift/src/cli/programme/watch.rs`,
  `crates/greenlift/src/cli/programme/watch/roots.rs`,
  `crates/greenlift/src/cli/programme/watch/roots/runs.rs`,
  `crates/greenlift/src/cli/programme/drive/tick.rs`,
  `features/work-programme-tickets.md`,
  `changes/root-resume-stops-on-signal.md`,
  `docs/programmes/fleet-orchestrator/huge-pond-the-root-resume-loop-stops-on-a-signal.md`

## Decision log

- 2026-12-29 — the runs after the loop are covered too: the feature's Rule
  already says nothing more is started after a signal.
- 2026-12-29 — Codex asked for a second whole `tick` in the test: kept as
  `watch --all --resume`, since a whole one starts the detached `stranded` pass.
- 2026-12-29 — the Picture leaves the sweep out (found in round 2, carried):
  it is skipped after a signal too.
- 2026-12-29 — the test signals from a fake `herdr`, which the tick runs
  synchronously between two resumes, so the timing needs no sleep.

## Verification

- Phase 1, two dead roots and a stuck relay, SIGTERM as the first resume opens
  its pane → exit 143, one `resumed root` line, no `relayed` line, no stamp
  for the second root → observed
- Phase 1, one dead root and a stuck relay, SIGINT at the same point → exit
  130, the root resumed, no `relayed` line, no relay entry in the root
  store's `events.json` (no attempt spent); a second tick with no signal
  then starts the relay → observed
- Both tests before the fix → they fail on the extra starts → observed: the
  second root resumed and the relay started after the signal
- Phase 1, the same two cases, then one more tick with no signal → the root not reached is resumed (two-root case), one `relayed` line appears, and the first root is not resumed again → observed, with `watch --all --resume`, the pass the tick runs
- Command: `cargo test -p greenlift --test programme_watch` → all pass → observed, with `programme_drive` and the
  `cli::programme` unit tests too
- Phase 1, the fake `herdr` logs its calls → `pane run` appears once and is the
  last call, so no sweep follows the signal → observed
- Each of the three guards removed in turn → a signal test fails each time →
  observed; both tests 25 times under 8 CPU burners → 25 passes
- Both signal tests with SIGINT ignored by the parent shell (`trap "" INT`) →
  both pass → observed

## Outcome

A signalled tick starts nothing after the resume under way: no root, no relay
or wait run, no herdr sweep. The unit of work it leaves is taken by the next
tick. Seen in tests with real signals, not on the live launchd job.

## Implementation review

- implementation-review (opus): approve-with-changes, Delta approve-with-changes; comment rewrapped, plan closed here; 123k tokens, 62 s.
- code-review-backend (sonnet): approve; 73k tokens, 30 s.
- code-review-language, rust (sonnet): approve; comment rewrapped; 56k tokens, 24 s.
- code-review-unix (sonnet): approve; the tests reset an inherited SIGINT ignore; 53k tokens, 33 s.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=a398cc21651f -->
