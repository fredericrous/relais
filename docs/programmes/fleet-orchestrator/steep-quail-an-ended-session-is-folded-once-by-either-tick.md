+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["homey-quill-each-tick-claims-a-ticket-on-the-primary-before"]
repos = ["relais"]
+++
# An ended session is folded once by either tick

## Question

The launching tick writes an ended session's `DONE`, `HELD` or no-report line
to its row, and `held`, attempts and rearm live there too, so no tick restarts
a ticket a peer holds. Folding is a lease on the row (`reported` to `folding`,
30 minutes, renewed while the run lives). The launching node folds; a peer may
claim the fold when that node's heartbeat is more than 180 s old or the row has
read `reported` for 10 minutes. The fold works on
`prog/<slug>/fold-<session8>`; before it starts and before it merges it reads
whether a PR from that branch already merged, and then only marks the row
`folded`. Events with no session (drained, main red) are rows keyed by their
event key.

## Look at

- lanky-bay's Resolution (point 4).
- `crates/greenlift-programme/src/programme/drive/store.rs` (`events.json`),
  `crates/relais/src/cli/programme/drive/events.rs` and `runs.rs`.

## Answer looks like

`cargo test -p relais --test fleet_fold` passes: two ticks see one report and
one fold runs; a folder that stops is replaced; a fold already merged is not
run again; a ticket held by one tick is not started by the other.

## Note from dark-cliff (2026-12-27)

dark-cliff's prune relies on the fold's `folded` row:

- A `folded` row keeps its report, and a successful report starts with the
  bare word `DONE`.
- An old folded row is never rewritten to `DONE`: a re-fold keeps its
  original date.
- The live check watches for the first `pruned` audit row and for repeated
  `57014` (statement timeout) errors.
