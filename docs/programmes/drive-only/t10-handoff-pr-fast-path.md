+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais", "skills"]
+++
# Why a wave boundary waits a whole CI cycle, and what can shorten it

## Question

The drive of agents-many-nodes reached effective parallelism 0.49 over 22 tickets. How much of the wall time is the Handoff pull request waiting for CI and merge, and which of these removes most of it: a map-only change that skips the code gate, a Handoff written to the driver's own branch merged later, or a Handoff that lives outside git for the clear and lands with the next ticket?

## Look at

- `homelab` merges of `prog/agents-many-nodes/*` from 2026-11-24 to 2026-11-28 (`git log origin/main --merges`), their PR open and merge times, and the `drive-wave*-handoff` ones.
- The programme skill's wave boundary step 6.
- ADR-0080's rule that the Handoff lands in the repository, never in memory.

## Answer looks like

A table of the wave boundaries with the minutes between the last ticket merge and the next wave's first claim, one cause per row, and a recommendation that keeps the ADR rule or names the amendment it needs.

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/drive-only/t10-handoff-pr-fast-path.md

Timings are git timestamps only (homelab merges of `prog/agents-many-nodes/*`, 2026-11-24 to 2026-11-27). The claim time is not in git, so each gap holds a fixed floor of the relay guard, the clear, steps 0 to 2 and the agent writing its plan. Forgejo CI times were not read.

| Boundary | Last ticket merge to Handoff branch | Handoff PR, first commit to merge | Handoff merge to next first commit | Total | Main cause |
|---|---|---|---|---|---|
| w5 | 0 min | 10 | 12 | 22 | Relaunch after the clear |
| w6 | 1 | 5 | 16 | 22 | Relaunch after the clear |
| w7 | 1 | 5 | 8 | 14 | Relaunch after the clear |
| w8 | 2 | 5 | 12 | 19 | Relaunch after the clear |
| w9 | 21 | 4 | 7 | 32 | Delay before the Handoff branch; probably a separate changelog PR (not proven) |

- **The premise was wrong.** The five boundaries add up to about 109 minutes of an 84-hour drive, roughly 2 percent. Each Handoff PR took 4 to 10 minutes in all, CI included. A boundary does not wait a whole CI cycle.
- **The lost time is inside waves.** an-t20 had no blockers yet went unclaimed from 11-24 19:30 to 11-25 17:47, while one sibling ran. an-t21's first two commits are 19 hours apart. Whether slots were free in those stretches is not verified. This is filed as t15.
- **The parallelism figure of 0.49 does not reproduce.** The same spans give about 2.1 (173 h of ticket spans over 84 h). The definition or the span approximation differs. t13 states its method and measures before and after with it.
- **The Handoff must stay in git.** The Handoff PRs of w5 to w8 create the next wave's ticket files, and `frontier` and `claim` read origin. A Handoff on an unmerged branch, or outside git, hides the next wave. Options 2 and 3 therefore break claims and save under 30 minutes over the whole drive.
- **ADR-0080's rule holds** (the Handoff lands in the repository, never in memory). No amendment.
- **Option 1**, a map-only change that skips the code gate, is a tidy-up worth a few minutes per boundary. It is not filed.
- **A conflict noted:** the w5 Handoff merged while an-t17 was still open, against step 6's "nothing in flight". t11 replaces that rule.
