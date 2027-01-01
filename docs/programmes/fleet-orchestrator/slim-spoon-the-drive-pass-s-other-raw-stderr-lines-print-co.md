+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the drive pass's other raw stderr lines print control characters

## Question

Filed from the leftovers of [steely-badger](steely-badger-drive-pass-lines-escape-control-characters-in-no.md) (greenlift PR #1912, merged as f837ffd307). steely-badger escaped the `under` lines and the head of each line in the drive pass. Other drive-pass lines still print a raw value to stderr: `drive failed: {error}`, `skipped: {reason}`, `could not write pass.log`, `watch failed`, and the map problem lines in `tick.rs` and `prepare.rs`. A path or error text holding an ESC or a tab can still reach the terminal there. Escape each such value through `holders::escaped`, the same rule as steely-badger, and keep the line's shape.

## Look at

- `crates/greenlift/src/cli/programme/drive/tick.rs`: the `drive failed` and `skipped` lines, and the `watch failed` line.
- `crates/greenlift/src/cli/programme/drive/prepare.rs`: the map problem lines.
- `crates/greenlift/src/cli/programme/drive/pass.rs`: the `could not write pass.log` line.
- `holders::escaped`, and the `control_characters_of_a_body_are_escaped_in_every_line` test beside the `pass::` tests.

## Answer looks like

A test makes each of these lines carry an ESC and a tab in its value and finds no raw ESC or tab on the printed line, with the rest of the line unchanged. A line that prints no external value is left as it is.
