---
status: done
branch: prog/fleet-orchestrator/sheer-belfry-killedintheinstall-points-home-at-the-temporary
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/sheer-belfry-killedintheinstall-points-home-at-the-temporary
plan-id: p-01MB5P4RJHYMTNQVJWZS4Y3AEW
---
# KilledInTheInstall points HOME at the temporary home

## Review panel

📍 relais · 1 phase · 163 words · next: Phase 1: land and merge. Panel: backend, lang:python, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve; 0 carried; words 103 → 163 (×1.58).
👉 **Decide:** none — approve if a test-only `HOME` patch plus one assertion closes the gap.
**Changed by review:** `revert` asserts a child sees the temporary `HOME`.

## Picture

```
test process --PATH,HOME--> fakes, unfaked commands
   before: HOME = real  -> ~/.claude reachable
   after:  HOME = temp  -> only the temporary home
```

The picture shows the one change: `HOME` moves from the real home to the temporary one.

## Goal

`KilledInTheInstall` (`scripts/test_greenlift_cutover.py`) patches `PATH` to
its fakes but leaves `HOME` real, so a command the test does not fake could
act on the real `~/.claude`. Patch `HOME` to the temporary home as well.

## Change

In `KilledInTheInstall.home`, the `patch.dict(os.environ, ...)` also sets
`"HOME": str(home)`. Test-only; no product code changes.

## Non-goals

No product code change.

## Code review
- relais: backend, lang:python, unix (tui left out: no output change)

## Phases

- [x] Phase 1: `scripts/test_greenlift_cutover.py`, the patch; `python3 -m unittest scripts.test_greenlift_cutover`
  stays green (24 tests); `revert` asserts a child process sees `HOME` as the temporary home, so removing the patch fails the tests; close the ticket with a Resolution.

## Full reviews (reference)

Round 1: backend approve-with-changes, python approve-with-changes (both: assert HOME, accepted), tui approve, unix approve. Round 2: all four approve.

## Verification

`python3 -m unittest scripts.test_greenlift_cutover`: 24 pass; with the `HOME` entry removed, the two `KilledInTheInstall` tests fail. `CLAUDE_CONFIG_DIR` and the other `OVERRIDES` are cleared from the environment too (code review finding).

<!-- panel: repos=relais adds= reviewers=backend,lang:python,tui,unix body-sha=c8c142eef61c -->
