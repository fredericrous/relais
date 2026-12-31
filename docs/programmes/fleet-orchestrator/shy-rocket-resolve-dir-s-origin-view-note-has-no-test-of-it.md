+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# resolve_dir's origin-view note has no test of its own

## Question

Filed from the leftovers of [ashen-garlic](ashen-garlic-stranded-and-list-print-later-lines-of-a-multi-l.md) (greenlift PR #1751, merged as 1d6690d3da). The origin-view note in `resolve_dir` (`check.rs:390`) has no test of its own. A multi-line git error while listing origin's ref might reach it. This is a reviewer's inference, not reproduced.

## Look at

In the greenlift repository (not in this checkout; the path is as the source session names it, unverified here):

- `check.rs:390` (`cli/programme`): the origin-view note in `resolve_dir`, and `listed_lines` as the rule it now uses.

## Answer looks like

A test that makes origin's ref listing fail with a multi-line git error and reads the printed lines: every one starts with `greenlift: `. If the error cannot reach that note, the ticket says so by test.

## Resolution

gist: a multi-line git error does reach the origin-view note, and a test holds that every line starts with `greenlift: `

An emptied `docs/programmes` tree object on `origin/main`'s commit makes `git ls-tree` fail with two lines (exit 128, or 1 with Apple git 2.50), and `resolve_dir` prints both headed, then reads the files. `frontier_heads_every_line_of_its_origin_view_note` in `crates/greenlift/tests/programme_claims.rs` drives the built binary on it; it fails when `say_notes` heads each note once. No product code changed. Plan: [origin-view note has its test](../../plans/2026-12-31-origin-view-note-has-its-test.md).
