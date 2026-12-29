+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a dead fold run's owner claim does not hold its rerun

## Question

Since thin-pier (PR #1587), every run of one fold works on the same branch,
`prog/<slug>/<id>-<session8>-fold`. If a fold run dies while it holds a
`greenbelay owner claim` on that branch or its worktree, the next run may be
refused, and answer `HELD wait: branch owned` on every rerun.

Does `greenbelay owner claim` refuse a rerun because of a dead run's claim? If
it does, what releases it: the drive at the run's end, or a liveness check in
the claim?

## Look at

- `crates/greenlift/src/cli/programme/drive/runs.rs`, how a run ends and what
  it releases.
- f41 and f76 in this map (owner claim, and its release at launch).

## Answer looks like

A test, or a recorded check, in which a fold run dies holding its claim and the
next run of that fold takes up the branch. A fix if it does not.

Found by thin-pier's session (PR #1587).
