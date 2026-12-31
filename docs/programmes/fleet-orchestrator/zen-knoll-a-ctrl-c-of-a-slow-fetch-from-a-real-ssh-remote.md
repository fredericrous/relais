+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a Ctrl-C of a slow fetch from a real SSH remote leaves no lock

## Question


Filed from the answer of [keen-silo](keen-silo-programme-load-and-stranded-git-calls-sigkilled.md) (greenlift PR #1858, merged as e4ba9769b5), the unix reviewer's check. The new tests hold only the local ref update with a `reference-transaction` hook.

## Look at

- A slow `git fetch` from a real SSH remote, interrupted with Ctrl-C through `greenlift programme stranded`.

## Answer looks like

After the Ctrl-C, no `*.lock` remains in the repository and the next `git fetch` succeeds; a failure is named with the lock path.
