+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# re-run the listed notes test on greenlift main

## Question

Filed from the leftovers of [frank-rain](../fleet-orchestrator/frank-rain-load-listed-notes-prefix-every-line-of-a-multi-l.md) (greenlift PR #1713, merged at 429e424).

The test `listed_tests::every_line_of_a_note_is_prefixed` passed before the push, but the rebase onto newer origin/main came after that run and was not re-run. Greenlift's CI skips the cargo test in `rnd` mode, so no run of it came after the rebase. Run the test on greenlift main at the merge commit 05121aadc0 and record the result in the Resolution; a failure is a new ticket.

## Look at

In the greenlift repository (not in this checkout): `listed_tests::every_line_of_a_note_is_prefixed`, in `check.rs` (`cli/programme`).

## Answer looks like

The test passes on greenlift main at 05121aadc0 (the command and its output line recorded in the Resolution), or a failure is filed as its own ticket.
