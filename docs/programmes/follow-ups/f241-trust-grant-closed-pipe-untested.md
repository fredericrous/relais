+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `trust grant` has no closed-pipe test

## Question

Filed from [f178](f178-remaining-println-closed-pipe.md)'s Resolution (PR #1111).
`trust grant` (one site in `crates/relais/src/cli/trust.rs`) moved onto
`out_line!`/`out_text!`, but it is not among the commands in
`remaining_text_commands_into_a_closed_pipe_keep_their_exit`. Should it get a
closed-pipe test: run into a closed pipe, asserting the exit matches the control
run, with no panic and no `writing stdout` on stderr, against a temporary home so
it never writes the person's `machine.toml`?

## Look at

- `remaining_text_commands_into_a_closed_pipe_keep_their_exit` in
  `crates/relais/tests/shared_state_cli.rs`, for the test shape to copy.
- The `grant` site in `crates/relais/src/cli/trust.rs`.

## Answer looks like

A merged closed-pipe test for `trust grant` against a temporary home, asserting
the closed-pipe run exits as its control does, with no panic and no
`writing stdout` on stderr. Or a Resolution that says why it cannot run that way.

## Resolution

(open)
