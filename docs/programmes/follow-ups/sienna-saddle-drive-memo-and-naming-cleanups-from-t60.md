+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Drive memo and naming cleanups from t60

## Question

Filed from the leftovers of fleet-orchestrator
[t60](../fleet-orchestrator/t60-pass-loads-the-map-once.md) (PR #1434), low
priority:

- the git memo rule (`load/git.rs`, `git_objects`) decides by matching
  argument strings;
- two types are named `Listing`;
- typed error causes are flattened to text;
- a panic's line gives no `--dry-run` command to reproduce it.

## Look at

- `crates/greenlift-programme/src/programme/load/git.rs` (`git_objects`).
- `crates/relais/src/cli/programme/drive/in_process.rs`.

## Answer looks like

A merged change, or a Resolution saying which of these are not worth doing.
