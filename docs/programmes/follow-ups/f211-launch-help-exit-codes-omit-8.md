+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The `launch --help` exit-code list omits exit 8

## Question

Filed from f187's session (PR #1134, 2026-12-17), a low finding of the
implementation review, left unfixed because a fix would change the reviewed
tree. The exit-code list in `launch --help` reads 0, 1, 2, 3, 4 and does not
include 8. The new paragraph below that list does name exit 8 (the tick-map
refusal), so the text contradicts itself by omission.

## Look at

- `crates/relais/src/cli/programme/launch.rs`, the `--help` text and its
  exit-code list;
- `claim_and_launch_help_name_the_drive_pass_variable_and_refusal` in
  `crates/relais/tests/programme_claims.rs`, which pins the paragraph.

## Answer looks like

The `launch --help` exit-code list includes 8 with the same meaning the
paragraph below it gives, and the test pins that the list names exit 8.
