+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The graph viewer's footer notice has not been seen in a real terminal

## Question

Filed from [f217](f217-graph-viewer-key-hints.md)'s final answer (PR #1217). The 2-second footer notice in `relais programme graph` (the "all columns fit" and "no worked ticket to follow" cases) passes its unit tests under `cargo test -p relais --bins programme::graph`, but nobody has run the viewer in a real terminal. Does the notice show on the screen's last row, clear after about 2 seconds, and leave the `?` key list and the failure screens unchanged, when the person presses the keys on `docs/programmes/phase8-learner`?

## Look at

- `crates/relais/src/cli/programme/graph/view.rs` and `tty.rs`.
- f217's Resolution and the plan `docs/plans/2026-12-19-graph-viewer-key-hints.md`.

## Answer looks like

A recorded terminal run (or a stated observation of one) on `docs/programmes/phase8-learner`, covering each of the three notices and the expiry; a defect filed as its own ticket if one shows.
