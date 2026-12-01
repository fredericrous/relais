+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "amont"]
+++
# Release-note conflicts serialise a drive

## Question

In the agents-many-nodes drive every merge made the next PR conflict in `CHANGELOG.md` and `docs/shared-state.md`, so the driver held a ready ticket for 16 hours and wrote "at most two agents on relais" into the Handoff (t15). What lets sibling tickets in one repository merge without that conflict: changelog fragments per PR, entries collected at release, or the driver merging main into branches already in flight? Does the fix belong in relais, in amont's land, or in the skill?

## Look at

- t15's Resolution.
- The relais and homelab PRs of the agents-many-nodes drive (#594, homelab #1294 to #1304): which files conflicted on each rebase.
- How `tag-release` and `amont land` treat `CHANGELOG.md` today, and the worktree-task F1 rule for a conflict that only keeps both sides of the release notes.

## Answer looks like

The count of conflicts per file in that drive, the option chosen with why, and the task ticket that builds it.
