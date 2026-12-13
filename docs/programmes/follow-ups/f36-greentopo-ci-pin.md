+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greengate"]
+++
# CI and the machine write HEADS.md with the same greentopo

## Question

Filed from the amont inbox (2026-11-27, this session, relais-modularise t05). amont's CI pins greentopo 2.0.0 (`ci.yaml` `GREENTOPO_VERSION`), while the Mac runs 3.0.0. A worktree-task pack refresh with `greentopo heads --write` writes one code span of the `work.programme-map` row with single backticks where 2.0.0 writes double, so heads-fresh fails on CI (greenharness/greengate#538). relais's `HEADS.md` had the same split. Should the CI pin move to 3.0.0, or should the refresh run the pinned version?

## Look at

- amont `.github/workflows/ci.yaml` (`Ensure greentopo`, `GREENTOPO_VERSION`) and relais's workflows.
- The worktree-task skill's fleet-pack refresh step.

## Answer looks like

One greentopo version for both CI and the refresh step, and a pack refresh on a fresh worktree that passes CI's heads-fresh first time.

## Resolution

2026-11-29: the pin moves with the machine, so CI and the refresh step run
one greentopo. #539 (2026-11-28) had already moved amont's pin from 2.0.0 to
3.0.0. By then the Mac ran 3.0.1, and in a fresh worktree from origin/main
`greentopo hook install --check` exited 1. It read the committed hook as
stale ("written by greentopo 3.0.0; this is 3.0.1") and printed "ci.yaml:103
pins GREENTOPO_VERSION 3.0.0; this is 3.0.1 — bump the pin in the same
change". greengate #564 (merged as 23296b1b) set the pin to 3.0.1. It ran
the skill's refresh in the same worktree: `add --check` returned 1, then
`greentopo add`, `heads --write` and `hook install --write`. Locally,
`check`, `traits --check`, `hook install --check` and `heads --check` all
exit 0, and the PR's 14 CI checks passed on the first push.

How the split stays closed: from 3.0.1, greentopo's own `hook install
--check` names a CI pin that differs from the running binary. A machine on a
newer greentopo therefore says so before its refresh can write a HEADS.md
that CI rejects. relais has no greentopo step in its workflows, so its CI
pins nothing. `heads --check` with 3.0.1 on relais origin/main reads current.
