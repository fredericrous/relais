+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais-fabric"]
+++
# relais-fabric PR 21 bump conflicts on FABRIC_N and needs a rebase or a close

## Question

The bot's v0.125.0 version-bump PR, relais-fabric #21, has been open since
2026-12-26 and conflicts with `FABRIC_N` (the release counter) after
`v0.124.0+fabric.9` (#34). Decide whether it is rebased onto main or closed,
and do that.

## Look at

- relais-fabric PR #21, its diff and its conflict against `origin/main`.
- relais-fabric PR #34 (`FABRIC_N` 8 to 9), which merged as `76be9c3`.
- The `tag-release` skill, for how the next version number is set.

## Answer looks like

- PR #21 is either rebased onto `origin/main` with `FABRIC_N` set to the
  next number and its CI green, then merged on green, or closed with a
  comment that names the release it lost to (`v0.124.0+fabric.9`).
- The bot's next bump is not blocked by this PR.
