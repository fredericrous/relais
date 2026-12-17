+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `programme launch --detach` has no closed-pipe test

## Question

Filed from [f178](f178-remaining-println-closed-pipe.md)'s Resolution (PR #1111).
`programme launch --detach` (`crates/relais/src/cli/programme/launch.rs`) moved
onto `out_line!`/`out_text!`, and no test covers it: the existing path needs a
live `claude` session. Can a fake launcher stand in for it, so that a
closed-pipe run of `--detach` exits as its control does, with no panic and no
`writing stdout` on stderr? Does the launcher seam the tests already use allow
that?

## Look at

- The `--detach` path in `crates/relais/src/cli/programme/launch.rs`.
- How the existing tests fake the launcher, if they do (`RELAIS_LAUNCHER` is the
  name to check first).
- `remaining_text_commands_into_a_closed_pipe_keep_their_exit` in
  `crates/relais/tests/shared_state_cli.rs`, for the test shape to copy.

## Answer looks like

A merged closed-pipe test for `programme launch --detach` through a fake
launcher, asserting the closed-pipe run exits as its control does, with no panic
and no `writing stdout` on stderr. Or a Resolution that says why a fake launcher
cannot stand in.

## Resolution

(open)
