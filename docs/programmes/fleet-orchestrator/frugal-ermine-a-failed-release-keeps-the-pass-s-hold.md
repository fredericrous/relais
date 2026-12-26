+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A failed release keeps the pass's hold

## Question

A `programme release` that fails still clears the pass's in-memory hold, so
the pass believes the ticket free while the primary still holds it. Keep the
hold (and report the failure) when the release fails.

Filed by the fold of homey-quill (PR #1491), from its leftovers (second implementation-review round).

## Look at

- `crates/greenlift/src/cli/programme/drive/read.rs`.

## Answer looks like

A test where the release fails: the pass's hold stays and the failure is
printed once.
