+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# orchestrator start --help says a raise resets the other nodes' steps

## Question

`relais orchestrator start --help` does not say that a raise of the shared
ceiling on a shared primary also resets every other node's budget step at its
next tick. A reader of the help cannot learn that from the CLI. Make the help
text say it. This is a TUI review finding from PR #1538, left outside that
ticket.

## Look at

- `crates/greenlift/src/cli/orchestrator.rs`: the `start` subcommand's help
  text (the `--every-day` and ceiling options).
- `docs/plans/2026-12-27-raised-ceiling-resets-steps.md`: the behaviour the help
  must describe.
- PR #1538 (greenharness/greenlift), the TUI review finding.

## Answer looks like

`start --help` states that, on a shared primary, raising the ceiling resets
every node's budget step at its next tick, and that a node on its own state is
unaffected. A test or help snapshot asserts the sentence. Nothing else in the
help changes.

## Resolution

gist: `start --help` says, under `--ceiling-micros`, that a raise on a shared primary resets every node's budget step.

The text sits on the `--ceiling-micros` option, which had none. The command's own
description is also the line `orchestrator --help` prints for `start`, so it stays
as it was. The help says that this node's step is reset at once and each other
node's at its next tick, that a node on subscription spend resets only for a raise
made without `--every-day`, and that a node on its own state is unaffected by
another node's raise. The test `start_help_says_what_a_raise_does_to_every_node`
asserts the whole text.

Plan: `docs/plans/2026-12-28-start-help-says-raise-resets.md`.
decided-by: agent (ADR-0080)
