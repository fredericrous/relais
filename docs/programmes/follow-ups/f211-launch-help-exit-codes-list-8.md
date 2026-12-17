+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `launch --help` exit-code list leaves out exit 8

## Question

Filed from f187's review (2026-12-17, PR #1134), a low finding left unfixed.
The `launch --help` exit-code list (0, 1, 2, 3, 4) does not include 8, the
refusal on a tick-driven map; only the paragraph below the list names it. Add
exit 8 to the list, and extend the f187 test
(`claim_and_launch_help_name_the_drive_pass_variable_and_refusal`) to pin it.
Check `claim --help` for the same gap.

## Look at

- `crates/relais/src/cli/programme/launch.rs` (the help text) and
  `crates/relais/tests/programme_claims.rs`.

## Answer looks like

The exit-code list of `launch --help` (and of `claim --help` if it has one)
names exit 8, with the test pinning it.

## Resolution

gist: `launch --help` now ends its exit list with `8 when the map is tick-driven and this is not a drive pass`; `claim --help` has no exit list, so it needed no change.

The `launch` test pins the tail (whitespace collapsed, since clap re-wraps). The test was run red on the old help first. Plan: `docs/plans/2026-12-17-launch-help-exit-8.md`.
