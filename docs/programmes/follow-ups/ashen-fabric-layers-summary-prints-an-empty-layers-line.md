+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenspotter"]
+++
# layers summary prints an empty layers line

## Question

greenspotter: `layers summary` prints an empty `layers` line when the contract has only `only_in` and `cycles` but no layers (seen on relais 2026-12-14); the SessionStart rule shows it.

## Look at

- greenspotter's `layers summary` command and the SessionStart rule that prints it

## Answer looks like

The line is omitted or says there are no layers, with a test.

## Done when

- The output for a contract without layers has no empty `layers` line.
