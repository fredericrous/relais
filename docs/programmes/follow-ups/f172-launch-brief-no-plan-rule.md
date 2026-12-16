+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# No Rule states the launch brief for a branch with no plan naming the ticket

## Question

Filed from [f134](f134-held-preview-rule-in-feature.md)'s final answer (PR #1010). f134 put the drive's relaunch of a preview `HELD` into `features/work-programme-tickets.md`. f80's other half is still in no Rule: `relais programme launch` reads `load::branch_plan` for every launch, and when the branch carries no plan naming the ticket its brief tells the session to add the plan as the next commit and land, and that a push-preview refusal is never a hold reason. Should a Rule in the feature file say it?

## Look at

- `features/work-programme-tickets.md`, the `## Rules` section and the `cli:relais programme launch` Scenario.
- f80's Resolution and `crates/relais/src/programme/` (`launch`, `load::branch_plan`).
- ADR-0098.

## Answer looks like

A Rule saying that launch tells a session whose branch has no plan naming the ticket to add the plan and land, and that a push-preview refusal is no hold reason; or a Resolution saying why no Rule is needed.

## Resolution

gist: `features/work-programme-tickets.md` now has a Rule that a launch brief for a branch with no plan naming the ticket tells the session to add the plan as the next commit and land, and that a push-preview refusal is never a hold reason; the code and its test already existed.

Plan: [docs/plans/2026-12-16-launch-brief-no-plan-rule.md](../../plans/2026-12-16-launch-brief-no-plan-rule.md).
