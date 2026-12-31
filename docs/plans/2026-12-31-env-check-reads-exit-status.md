---
status: done
branch: prog/fleet-orchestrator/direct-bud-killedintheinstall-env-check-reads-its-exit-stat
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/direct-bud-killedintheinstall-env-check-reads-its-exit-stat
plan-id: p-01MB6NQNESDXMDZHBHBHP3AFRS
---
# Env check reads its exit status

## Review panel

📍 relais · 1 phase · 162 words · next: Phase 1: commit, review, land. Panel: backend, lang:python, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve; 0 carried; words 155 → 162 (×1.05).
👉 **Decide:** none — approve if one test assertion closes the gap.
**Changed by review:** Phase 1 passes `stderr` as the assertion message.

## Picture

```
 mac.attempt(["env"])  ->  returncode == 0 ?  --no--> test fails here
                                 | yes
                                 v
              stdout lines filtered for cutover.OVERRIDES == []
```

One assertion between the call and the filter: that is the whole change.

## Goal

Every programme drives itself with no person in the loop (the map's Destination). The cutover tests stay trustworthy: `KilledInTheInstall.revert` filters the output of `env` for leaked `cutover.OVERRIDES` variables, so a failed `env` (empty stdout) must not pass that check.

## Non-goals

- No change to `scripts/greenlift-cutover.py`.

## Code review

- relais: none — one assertion in a Python test, no product code

## Phases

- [x] Phase 1 — keep the `env` result and assert `returncode == 0` (with its `stderr` as the assertion message) before filtering its stdout: `scripts/test_greenlift_cutover.py`

## Verification

- `python3 scripts/test_greenlift_cutover.py` passes.
- With `env` swapped for `false` in the call (temporary), the test fails at the new assertion; not committed.


## Verification record

- `python3 scripts/test_greenlift_cutover.py` → expected pass → 34 tests OK.
- `env` swapped for `false` (temporary) → expected failure at the new assertion → 2 failures, `1 != 0`; swap removed, 34 tests OK.

## Implementation review

- implementation-review (opus): approve, no findings. Its advisory `unmapped` note (no feature file owns the cutover test path) is the open follow-up grand-lute; deliberate: not this ticket.

## Full reviews (reference)

Round 1 (sonnet): backend, lang:python approve, no findings; tui and unix approve, one low each (pass `stderr` as the assertion message), accepted and applied once.
Round 2: backend, lang:python, tui, unix approve; the low finding resolved, none new.
codex: not run (ticket session in a drive).

<!-- panel: repos=relais adds= reviewers=backend,lang:python,tui,unix body-sha=295cd2eaad29 -->
