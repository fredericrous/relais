+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Two sessions cannot file tickets under the same id

## Question

A session files a ticket by taking the next free number it sees on its own checkout, so parallel sessions pick the same id. On 2026-12-17/18 this gave: two PRs each filing f217 to f220; a duplicate f221 on main that turned `programmes (ticket ids are unique)` red on every PR branched from it; and 29 tickets on 22 stranded PRs that had to be renumbered by hand (#1192).

Which mechanism hands out an id that is unique across concurrent sessions, unmerged branches and several nodes (a reservation under the programme lock, one the forge holds, non-sequential ids, or a provisional id made final at merge), and which verb files a ticket with it?

## Look at

- Every place that files a ticket: the programme skill's filing text, the fold brief in `drive.rs`, the inbox filing in worktree-task's handoff.
- #1066 (the uniqueness check), #1186 and #1192 (the renumberings).

## Answer looks like

A filing verb that every filer uses, with tests: two concurrent allocations differ; an id held by an unmerged branch is not handed out; two PRs that each pass alone cannot merge into a duplicate.
