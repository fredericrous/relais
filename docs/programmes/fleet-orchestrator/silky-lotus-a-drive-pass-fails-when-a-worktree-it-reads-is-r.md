+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A drive pass fails when a worktree it reads is removed mid-pass

## Question

Filed from t62's leftovers (PR #1283, 2026-12-23). A drive pass fails for a
whole programme when a worktree it is reading is removed mid-pass, with
`git failed in …: spawn: No such file or directory`. Seen on
`relais/follow-ups`, `relais/homelab-offload` and `greenbelay/follow-ups`.
Should the pass treat a worktree that vanished during its read as a skipped
read (the launch or ticket keeps its state, the rest of the programme still
drives), rather than failing the programme? Read the pass's git calls and
where a missing worktree turns into an error before choosing.

## Look at

- The programme drive pass: the git calls that read a launch's worktree
  (`crates/relais/src/cli/programme/`), and where `git failed in` is produced.
- The worktree removal that races it: `reap` and the sweep (see the sibling
  ticket on the worktree-sweep skill).

## Answer looks like

A change that makes a vanished worktree a logged, skipped read for that
ticket only, with a test that removes a worktree between two reads and shows
the programme's other tickets still drive; or a recorded no-change reason.
