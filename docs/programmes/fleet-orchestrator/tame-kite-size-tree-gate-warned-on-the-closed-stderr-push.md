+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# size-tree gate warned on the closed-stderr push and nothing explains it

## Question

Filed from the leftovers of [sour-snail](sour-snail-stranded-and-reclaim-notes-survive-a-closed-stde.md) (greenlift PR #1853, merged as 9bb142b2c8). Its push ran the `pre-push-greenspotter-size-tree` gate, which failed in warn-only mode, and the session's search of the gate's output for the changed file names matched nothing. Nobody has read the gate's output for its cause. Why does the gate warn on this push, and is the warning a real size problem in the changed files or a false positive of the gate?

## Look at

- The gate's output from the push of 9bb142b2c8's branch (the `greengate` push hook log) and the `pre-push-greenspotter-size-tree` configuration in the greenlift repository.
- The changed files of PR #1853, to compare the gate's file list with them.

## Answer looks like

A reason for the warning is named from the gate's output: either a size breach in one of the changed files, with the file and its measure, or a false positive, with the rule that misfires. If it is a breach, the answer names the file for a follow-up. If it is a false positive, the answer names the gate rule to fix.
