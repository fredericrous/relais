---
canonical: decisions:docs/plans/2026-12-26-rust-repos-take-mode-job.md
phases: [1]
ticket: decisions:rnd-ci-rollout/t03-migrate-rust-github
canonical-plan-id: p-01MAQVYP50MFZB444WCP9MMQDE
status: active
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
