+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Two moved stdout sites have no closed-pipe test

## Question

Filed from [f178](f178-remaining-println-closed-pipe.md)'s Resolution (PR #1111). Six more files moved onto `out_line!`/`out_text!`, and `remaining_text_commands_into_a_closed_pipe_keep_their_exit` covers seven commands. Two moved sites have no closed-pipe test: `trust grant` (one site, moved but untested) and `programme launch --detach` (no test, since the test needs a live `claude` session). Should each get a closed-pipe test, `trust grant` against a temporary home so it never writes the person's `machine.toml`, and `programme launch --detach` through a fake launcher, as the actor-launcher path allows?

## Look at

- `remaining_text_commands_into_a_closed_pipe_keep_their_exit` in `crates/relais/tests/shared_state_cli.rs`, for the test shape to copy.
- `crates/relais/src/cli/trust.rs` (the `grant` site) and `crates/relais/src/cli/programme/launch.rs` (the `--detach` path).
- f178's Resolution, for what the test is meant to pin: exit code equal to the control run, no panic, no `writing stdout` on stderr.

## Answer looks like

A merged change with one closed-pipe test for `trust grant` and one for `programme launch --detach`, each asserting the closed-pipe run exits as its control does, or a Resolution that says why one of them cannot be tested without a live session.

## Resolution

(open)
