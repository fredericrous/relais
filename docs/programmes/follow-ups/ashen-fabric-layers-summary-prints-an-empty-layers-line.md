+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: greenspotter omits the empty `layers` line and heading for a contract without layers (greenspotter#113)

Merged as greenspotter#113 (merge `580bd3c`). `layers summary` omits the `layers` line and
`layers explain` omits the `layers, inner first` heading when the contract declares no layers,
with tests in `tests/layers.rs`. Output for a contract with layers is unchanged. The change is
on greenspotter's main under `## Unreleased`: an installed greenspotter shows it after its next
release.
