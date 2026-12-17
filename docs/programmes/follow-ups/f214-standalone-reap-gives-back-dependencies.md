+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The standalone `relais programme reap` does not give back dependency directories

## Question

f200 gave a held ticket's worktree back its ignored dependency directories
(`node_modules`, `target`, `.venv`) a day after its session ended, when its
branch is on origin and its tree is clean. The give-back runs inside the
drive pass (`programme/reap/give_back.rs`). The standalone
`relais programme reap` command does not run it, so a person who reaps by
hand leaves those directories in place.

Should the standalone `reap` run the same give-back, under the same gates
(real directories only, clean tree, HEAD equal to `origin/prog/<slug>/<id>`,
no process inside), or should it stay a pure removal?

## Look at

- `crates/greenlift-programme/src/programme/reap/give_back.rs`: the gates
  and the rename-then-delete order.
- The `reap` command in `crates/relais/src/cli/programme.rs`.
- f200's Resolution, item 3.

## Answer looks like

A test runs the standalone `reap` on a held ticket whose branch is pushed
and whose tree is clean, and the dependency directories are gone afterward.
A test with an unpushed branch leaves them in place. Before the fix, the
first test keeps them.
