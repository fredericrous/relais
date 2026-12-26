---
canonical: decisions:docs/plans/2026-12-26-rust-repos-take-mode-job.md
phases: [1]
ticket: decisions:rnd-ci-rollout/t03-migrate-rust-github
canonical-plan-id: p-01MAQVYP50MFZB444WCP9MMQDE
status: done
---
# The Rust repositories take the mode job (relais)

Part of [The Rust repositories take the mode job](https://github.com/fredericrous/decisions/blob/main/docs/plans/2026-12-26-rust-repos-take-mode-job.md).

## Code review

- relais: backend, lang:python, platform (unix, tui left out: CI scripts, no command a person types)

## Implementation review

- implementation-review: approve-with-changes, then the same on the Delta; every finding fixed, the last (a missing evidence row) in the canonical plan's Outcome. 212k tokens, 200 s.
- backend: approve-with-changes twice; four resolved. deliberate: an older commit's re-run becomes the newest baseline (labels only, next save corrects it; goes to greengate); a failed save hides the ids in the status (the run summary lists them). 131k, 119 s.
- lang:python: approve-with-changes twice; four resolved. deliberate: a non-string `result` in `JOBS` raises `TypeError` (GitHub never sends one, and the join still fails and posts `failure`). 89k, 49 s.
- platform: approve-with-changes twice; both resolved. deliberate: the same re-run limit. 101k, 87 s.

## Outcome

- #1444 merged as `1d7f0fc4` on `greensummit/push-gate` `success`, with every job but `mode` skipped on the pull request; its `mode` log shows the ticket-id check ran.
- Main's run 51901462763 (`1d7f0fc4`) posted `greensummit/main-tests` `failure`, naming `test-ubuntu-latest:programme_drive::a_released_parked_ticket_starts_on_its_due_date_not_before`: the one test that failed there, flaky before this change too (run 51893427593; ticket `hushy-mural`). `sign` signed macOS and Windows and left the red Ubuntu leg unsigned.
- Run 51901638272 (`f501ed93`) failed on the same test alone, named with the same id and `red main since 1d7f0fc`: the baseline carries from one run to the next.
- Run 51902735199 (`8d419d2f`) passed every job (`mode`, `lint`, `plan`, `programmes`, `msrv`, `plugin`, the three test legs), posted `main green`, and `sign` signed all three, which is what a release waits for.
