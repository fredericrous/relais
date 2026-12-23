+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Name an owner for the greengate.conf push-gate manifest

## Question

Filed from f192's final answer (PR #1292). `greengate.conf` holds this
repository's pre-push gates, and no feature file owns that push-gate manifest, so
a change to it has no feature file to update. The implementation review raised
this as advisory. Which feature file owns it, or should one be created?

## Look at

- `greengate.conf` at the repository root, and the hook list in `AGENTS.md`.
- `features/` for a file that names the push gates.

## Answer looks like

A named owner: an existing feature file or a new one, which links the manifest,
landed in a PR.
