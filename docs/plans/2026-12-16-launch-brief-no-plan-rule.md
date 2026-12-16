---
status: done
branch: prog/follow-ups/f172-launch-brief-no-plan-rule
repos: [relais]
ticket: relais:follow-ups/f172-launch-brief-no-plan-rule
---
# A Rule for the launch brief of a branch with no plan

## Context

`relais programme launch` already tells a session whose `prog/<slug>/<id>`
branch exists with no plan naming the ticket to add the plan as the next
commit and land, and that a push-preview refusal is never a hold reason
(`launch.rs` `brief`, `plan_missing`, pinned by a unit test). No Rule in
`features/work-programme-tickets.md` states it; f134 put only the drive's
relaunch of a preview `HELD` there.

## Change

One Rule in `features/work-programme-tickets.md` beside the f134 one. No code
change: the behaviour and its test exist.

## Verification

The repository's feature-file checks (`amont` gates on push).
