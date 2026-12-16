+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# relais is in mode `rnd` but its CI never posts `greensummit/push-gate`

## Question

Commit 3bc69c4a4 (2026-12-14, "chore(ci): declare rnd mode") added
`set mode rnd` to `greengate.conf` and the `rnd` paragraph to `AGENTS.md`.
That paragraph says a PR's CI verifies the push gate's signed attestation
and posts `greensummit/push-gate`, which is the PR's green. But
`.github/workflows/ci.yaml` has no job that does this. It still runs the
full suite on each PR. No relais PR head has ever carried the status
(checked: #1104, #1102, #1062, #943, all merged by hand without it).

`merge-when-green` takes only that status as green in `rnd` mode, and it
never merges on a timeout. So no agent can merge a relais PR: f171's
PR #1100 is held on this, and every drive fold PR will be held the same way.

Which way does relais go: add the greengate mode job to CI (as the
project-modes pilots did, from greengate's `templates/ci/` at the
installed version), or go back to mode `full` until it is wired?

## Look at

- `greengate.conf` (the `set mode rnd` block) and `AGENTS.md` (the mode
  paragraph); `.github/workflows/ci.yaml`.
- decisions `docs/programmes/project-modes/` t03 (CI and merge surface),
  t09 (build pilots), t20 (ticket-vision mode sync: the inline mode job).
- `~/.claude/skills/merge-when-green/SKILL.md`, its `rnd` section.

## Answer looks like

A merged PR after which a new relais PR head shows `greensummit/push-gate`
`success` (or mode `full` again, with `AGENTS.md` regenerated), and then
#1100 relaunched and merged.
