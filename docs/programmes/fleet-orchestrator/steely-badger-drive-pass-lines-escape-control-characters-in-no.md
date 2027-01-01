+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# drive pass lines escape control characters in note bodies

## Question


Filed from the leftovers of [nutmeg-bison](nutmeg-bison-note-bodies-escape-control-characters.md) (greenlift PR #1874, merged as 3c9e1b754d; found by reading the code, not reproduced).

`under` and `headed_lines` in `crates/greenlift/src/cli/programme/drive/pass.rs` split a note body on `\n` and `\r` but escape nothing, so an ESC or a tab in a quoted path reaches the terminal raw. Escape the control characters of each line through `holders::escaped`, as `headed_lines` in `check.rs` now does.

## Look at

- `under` and `headed_lines` in `crates/greenlift/src/cli/programme/drive/pass.rs`.
- `control_characters_of_a_note_line_are_escaped` in the `check.rs` tests.

## Answer looks like

A test with a note body holding an ESC and a tab finds both escaped in every line the drive pass prints, while the `\n` and `\r` splits still head each line.

## Resolution

gist: `under` and the unheaded fallback of `headed_lines` in the drive pass escape control characters through `holders::escaped`; test `control_characters_of_a_body_are_escaped_in_every_line`.

The head of each line (a map slug included) is escaped too; the unheaded fallback stays one line.
