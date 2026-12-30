+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# reap, stranded, take and reclaim print later lines of a multi-line note bare

## Question

Filed from the leftovers of [ashen-garlic](ashen-garlic-stranded-and-list-print-later-lines-of-a-multi-l.md) (greenlift PR #1751, merged as 1d6690d3da). That PR routed `resolve_dir`, `stranded`, `list`, `next`, `reap` and `waits` through the per-line rule of `load_listed`, so every line of a listed or resolution note starts with `greenlift: `.

Other note prints still head only the first line: `reap {slug}: {note}` in `reap.rs`, `stranded: {name}: {note}` in `stranded/repository.rs`, and the note loops in `take.rs` and `reclaim.rs`. The session did not check whether any of these notes can span lines, so it is not known whether any of them prints a bare later line.

## Look at

In the greenlift repository (not in this checkout; the paths are as the source ticket names them, unverified here):

- `reap.rs`: the `reap {slug}: {note}` print.
- `stranded/repository.rs`: the `stranded: {name}: {note}` print.
- `take.rs` and `reclaim.rs`: their note loops.
- `check.rs` (`cli/programme`): `listed_lines`, the rule to reuse.

## Answer looks like

For each of the four sites, either a test with a multi-line note that reads every printed line and finds each one starting with `greenlift: `, or a note showing by test that the text is one line on that path (then no change).
