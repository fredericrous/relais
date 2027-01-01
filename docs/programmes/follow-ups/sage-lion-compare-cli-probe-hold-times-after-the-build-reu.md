+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2027-01-01"
+++
# compare cli-probe hold times after the build reuse

## Question

Compare a week of `cli-probe` hold times for relais worktrees in `waits.jsonl`
with the earlier medians (pearly-dusk, PR #1388). Report the share under 30 s,
the median and the p95. Before-count: 248 s first run (523 runs), 205 s later
runs (798 runs), 2026-12-25.

## Look at

`waits.jsonl`, `scripts/cli-probe-build.sh`.

## Answer looks like

A short table of the share under 30 s, the median and the p95, beside the
before-figures.

## Resolution

gist: after the build reuse, half of the cli-probe runs (51%) hold their slot under 30 s, against 0.3% before; the median fell from 219 s to 30 s and the p95 from 601 s to 317 s.

Hold time of `pre-push-greenspotter-cli-probe`, relais worktrees, from
`waits.jsonl` and its rotated file, read 2027-01-01 03:04:

| | runs | under 30 s | median | p95 |
| --- | --- | --- | --- | --- |
| before, first run in a worktree | 525 | 0% | 252 s | 601 s |
| before, later runs | 809 | 0.5% | 206 s | 600 s |
| **before, all** | 1334 | 0.3% | 219 s | 601 s |
| after, first run in a worktree | 183 | 35% | 81 s | 344 s |
| after, later runs | 385 | 58% | 20 s | 288 s |
| **after, all** | 568 | 51% | 30 s | 317 s |

- **Windows.** Before: 2026-12-03 to the merge of #1388 (2026-12-25 05:22
  local). After: the merge to 2027-01-01 02:56, 6.9 days.
- **Same population as the before-figures.** A run counts when the directory
  name of its `repo` starts with `relais`. The before rows then give 252 s over
  525 runs and 206 s over 809, against the recorded 248 s over 523 and 205 s
  over 798. Worktrees with other names (such as `/private/tmp/wt-t35`) are left
  out of both sides.
- **The gain holds but is partial.** 280 of 568 runs still took 30 s or more.
  The script builds cold when the worktree is dirty, on another tree or was
  never built, and it waits for a cargo build under way there. A branch cut
  before #1388 does not have the script. The ledger records none of these, so
  the share of each is not known. It does not record the gate's verdict either,
  so a run that failed early would count as a short one.
