+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Fix the lint findings on code t36 moved unchanged

## Question

Filed from [t36](../relais-modularise/t36-split-cli-programme-files.md)'s
final answer (PR #1253). The split moved code unchanged from `origin/main`,
and a lint pass over the moved files finds:

- `&mut` output parameters in `drive/eligible.rs`, `drive/pass.rs`,
  `drive/tick.rs`, `drive/steps.rs` and `watch/roots/runs.rs`;
- the name `value` in `drive/tick.rs` and the `let mut value` in `watch.rs`;
- the name `par_map` (`check.rs`, called from `list.rs` and `next.rs`);
- the `partial: bool` parameter in `next.rs`;
- `let _ = queued()` in `launch/viewer.rs`.

t36's implementation review counted 40 candidate lines and ruled each one
unchanged from main (the fold of t36 added the `drive/steps.rs`, `watch.rs`,
`par_map` and `partial: bool` items; t36's answer placed the `value` and
`par_map` names in `watch/roots.rs`, where they are not).

Can each be fixed without changing behaviour?

## Look at

- The files above under `crates/relais/src/cli/programme/`, once t36 has landed.

## Answer looks like

A PR returns values in place of the `&mut` output parameters, renames `value`
and `par_map`, replaces the `partial: bool` flag with a two-variant enum, and
handles the result of `queued()` in place of discarding it. `make lint`
and the programme tests stay green.

## Not yet specified

None.

## Out of scope

- Any move or split of these files (t36).
