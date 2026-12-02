+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t04-adr-drive-is-the-only-mode"]
repos = ["skills"]
+++
# The worktree-task Handoff section ends in a drive

## Question

Boundary 3 and the programme steps of the Handoff section in `parts/workflow/skills/worktree-task/SKILL.md` end a ticket with a one-ticket `next:` line from `relais programme next --claim`. A ticket session started by a driver reports to it and ends; a driver ends with the drive line. Rewrite those steps.

## Look at

- `parts/workflow/skills/worktree-task/SKILL.md`, Handoff, "Steps" step 4, and the size boundary variant.
- t04's Resolution.

## Answer looks like

The skill carries no one-ticket `next:` rule. A skills release and the installed copy carry it. The size boundary keeps its own resume line, which names the ticket, because that session continues its own ticket.

## Resolution

decided-by: agent (ADR-0092). Plan `docs/plans/2026-12-02-handoff-ends-in-a-drive.md` in greenharness/skills, PR #70 (merge `9c297d8`), released as skills v0.31.1; grh pins it in PR #77 (grh v0.16.10, Homebrew tap 0.16.10).

gist: the skills end a driver with the drive line `resume <repo> <slug> drive: <ids>` from `relais programme next --from`, and a ticket session a driver started reports `DONE`/`HELD` with no clear line; the size boundary keeps its one-ticket resume line.

- **Changed.** `worktree-task` Handoff step 4: the one-ticket `next --claim` rule is gone; exit 22 keeps the `parked:` line. `merge-when-green` step 7 and `tag-release` step 7 carry the same rule, cross-referenced to `worktree-task`. The size boundary's "run no next" no longer says `--claim`. Land-the-plan step 5: a driver-started ticket session skips the claim, since the driver claimed under that session's id.
- **Installed.** `grh install workflow -y` at grh 0.16.10 (Homebrew 0.16.10) placed skills 82 files; `worktree-task`, `merge-when-green` and `tag-release` carry no `--claim`, and `worktree-task` carries the drive line.
- **Fog.** The driver loop's behaviour (that `next` prints the drive line and reserves nothing, and that the driver's claim is the arbiter) was checked by reading the relais skill, not run against a live programme.
- **Follow-ups.** The plan-review round 1 ledger row was not recorded (no transcript); `greenspotter-cli-probe` was deferred to CI on the grh tag push; the plan-review ledger and the stale `skills-wt-t18` worktree are separate.

