+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# programmes job a required check

## Question

`main` has no required checks, so the guarantee that a duplicate id cannot reach main holds only while every merge waits for the `programmes` job (merge-when-green and `greengate ship` do today). Should `programmes (ticket ids are unique)` become a required status check on relais's `main`, and what does that cost the docs-only and rnd merge paths?

## Look at

`gh api repos/fredericrous/relais/branches/main/protection`; merge-when-green R&D and docs-only paths

## Answer looks like

A yes/no with the cost named, including a red job blocking unrelated PRs (for example exit 23 when the ref fetch fails), and the protection change applied if yes.
