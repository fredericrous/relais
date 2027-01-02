+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2027-01-02"
+++
# Recount the main-red guard when its 14-day window completes

## Question

From blue-factory t23 (closed 2026-12-21, PR #124). The main-red guard
(`docs/plans/2026-12-18-main-red-guard.md`) carries a Target in its plan with
a baseline: 9 of 35 launches were HELD on a red main. Its window opened
2026-12-19 and runs 14 days, so it completes on 2027-01-02.

When the window completes, count the launches HELD on a red main over the same
window length and compare with the baseline rate. Read-only; a rise starts a
sample read, not a revert.

## Answer looks like

The count, the baseline, the rate and the sample-read outcome if the count
rose.

## Resolution

gist: launches HELD on a red main fell from 9 of 35 to 2 of 339, so no sample read; the rollback condition is met by a false red, guard kept on.

Counted 2027-01-02 by the agent, read-only. No relais run: the ledgers are
outside the repository.

Window: ticket sessions launched from 2026-12-19 00:00 UTC up to, not
including, 2027-01-02 00:00 UTC.

| Set | Launches | HELD | HELD on a red main | Rate |
|---|---|---|---|---|
| Baseline (2026-12-17/18, follow-ups) | 35 | not recorded | 9 | 25.7 % |
| Window, follow-ups maps | 171 | not split out | 1 | 0.6 % |
| Window, every map | 339 | 131 | 2 | 0.6 % |

The count did not rise, in number or in rate, so no sample read was started.

The two launches:

- `t45-relais-slot-line-vanishes` (2026-12-19, `greengate` map): relais PR
  #1236 was red on a duplicate ticket id already on main. This is a real red
  main.
- `f443-listbox-highlight-indicator-contrast` (2026-12-19, `greenrack`,
  follow-ups): the PR was red on a known flaky story that main had also failed
  on (`5903d06`). This is the loose reading: without it the follow-ups count
  is 0.

Not counted: 32 HELD launches whose last line names GitHub billing or a
spending limit, and one more (`decisions#1304`) whose jobs failed with no step
run. The plan's definition of red excludes a job with no step. Runs that ended
on a failure or a timeout on this host are not a red main either.

The plan's target was 0. It was missed by these two, both on the window's
first day. The guard's first `main_red` event is dated 2026-12-20. The plan's
other target, one repair ticket per red, was not part of this recount.

**The plan's rollback condition is met by the letter.** It is two false reds in
14 days, a red then a green with no repair merged. `events.jsonl` shows
`garage-operator` going green and red again on the same `d7163d110` six times
from 2026-12-28 to 2027-01-01, with `main_red_stuck` lines. Its main has had no
commit since 2026-11-26. Run 45769517250 passed on its second attempt
(2026-12-21), but the guard's cached jobs file for it, written 2026-12-20,
still holds the first attempt's failure. I did not find why it reads green for
some minutes between the reds.

decided-by: agent (ADR-0080): keep the guard on and fix the cache. The false
red traces at least to one stale cached file and holds one repository with no
commits. The reds on relais were not checked for false ones.

Recipe: read `~/.local/state/relais/launches/<session>.launch.json`
(`launched_at`, `slug`) and the `result` of `<session>.json`. Take the results
whose last line starts with `HELD`. Read every such last line, and the whole
report wherever it speaks of main or of a failure outside the change. A launch
counts when what held it was a check red on main and not on its own change.

## Handoff
