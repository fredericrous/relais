+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Ctrl-C on programme list leaves no git behind

## Question

Filed by the fold of fleet-orchestrator
[sheer-hare](../fleet-orchestrator/sheer-hare-main-red-git-text-has-a-deadline.md)
(PR #1480), from a reviewer's note in its session, read from the code and not
reproduced. Does Ctrl-C on `relais programme list`, while its read of
`origin` (`repo_ref_for`) hangs, leave a `git` process running? If it does,
make the interrupt end the child.

## Look at

- `relais programme list` and its `origin` read through `repo_ref_for`.
- The bounded git helper (`git_answer`, `crates/greenlift-programme/src/load/git.rs`)
  and how it handles SIGINT.

## Answer looks like

A reproduction with a fake git that hangs on the `origin` read, Ctrl-C sent,
and `pgrep` showing whether git outlives the command; a fix and a test if it
does, else a closed ticket that says it does not.

## Handoff

## Resolution
