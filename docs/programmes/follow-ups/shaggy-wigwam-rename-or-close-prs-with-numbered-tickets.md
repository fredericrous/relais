+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# rename or close PRs with numbered tickets

## Question

Once the `programmes` job enforces allocated ids (plan 2026-12-18-ticket-id-allocator, PR 4), every open PR that adds a numbered ticket (`f224-…`) goes red. Which of them are live work to rename with `relais programme rename-ticket follow-ups <stem>`, and which are stale folds whose tickets are already on main and should close?

Re-read each before acting; the list from 2026-12-18 is #1168, #1153, #1136, #1135, #1129, #1127, #1126, #1117, #1108, #1107, #1085, #1070, #1064, #1063, #1029, #969, #968, #941, #920, #894, #1043, #948. A renamed PR follows the rename-ticket migration recipe (new branch and replacement PR; GitHub closes a PR whose head branch is renamed).

Done when no open PR adds a numbered ticket.

## Look at

`gh pr list --state open`, each PR's added `docs/programmes/*/f*.md`; `crates/relais/src/cli/programme/rename_ticket.rs` (migration recipe)

## Answer looks like

A table PR → renamed (new PR number) or closed (ticket already on main as <stem>); no open PR adds a numbered ticket. A PR is closed only when its ticket's stem (or its Question) is already on main; a live PR gets its replacement PR opened before the old one is closed. Closing a PR deletes no branch until the table has been reviewed. Consider `mode = "hitl"`: the work is bulk and hard to undo. The table comes from a dry run, and closing needs an explicit `--yes`.
