+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# tick exits 3 only when its watch succeeded

## Question

`tick` exits 3 even when its watch failed, and
`changes/tick-claims-on-the-primary.md` names only `drive` as exiting 3. Make a
failed watch exit with its own failure status, and name `tick` in the change
note.

Filed by the fold of homey-quill (PR #1491), from its leftovers (second implementation-review round).

## Look at

- `crates/greenlift/src/cli/programme/drive/tick.rs`; `changes/tick-claims-on-the-primary.md`.

## Answer looks like

A test where the watch fails: `tick` does not exit 3; the change note names
`tick` and `drive`.
