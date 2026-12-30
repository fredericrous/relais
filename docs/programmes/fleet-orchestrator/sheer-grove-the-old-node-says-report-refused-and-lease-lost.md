+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the old node says report refused and lease lost once

## Question

From rural-nectar (greenlift PR #1685), filed by its fold.
The old node repeats its `report of <session> refused` and `lease lost` lines on
every pass after a takeover. Each should be said once, as nutty-fawn did for
`say-refused`.

## Look at

- rural-nectar's evidence `~/.claude/greenbelay/attestations/rural-nectar/`.
- [nutty-fawn](nutty-fawn-say-refused-says-its-line-once-across-drive-pass.md).

## Answer looks like

Across two passes of the old node each line appears once, with a test that fails
without the change.
