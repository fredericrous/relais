+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# reap error and skipped-map lines head every line

## Question

Filed from the leftovers of [brave-hazel](brave-hazel-reap-stranded-take-and-reclaim-print-later-lines.md) (greenlift PR #1790, merged as 0aab993559); out of that ticket's scope.

brave-hazel headed every line of the reap's note, but two other prints on the reap path still head only their first line: the `{error}` print near `crates/greenlift/src/cli/programme/reap.rs:381` and the `skipped_map` lines that carry a `{cause}`. An error or a cause can span lines, so their later lines print bare.

## Look at

- `crates/greenlift/src/cli/programme/reap.rs`: the `{error}` print and the `skipped_map` lines.
- `headed_lines` in `crates/greenlift/src/cli/programme/check.rs`, the rule to reuse.
- The reap note test `every_line_of_a_reap_note_keeps_the_head`, as a model.

## Answer looks like

For each print, a test with a multi-line error or cause reads every printed line and finds each starting with its head, or a test showing the text is one line on that path (then no change).
