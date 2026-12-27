+++
type = "task"
mode = "afk"
status = "open"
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
