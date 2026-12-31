+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a head holding a newline splits a headed note line

## Question

Filed from the leftovers of [brave-hazel](brave-hazel-reap-stranded-take-and-reclaim-print-later-lines.md) (greenlift PR #1790, merged as 0aab993559); Codex's medium finding in its plan review, left unfixed.

`headed_lines(head, notes)` in `crates/greenlift/src/cli/programme/check.rs` repeats a site's head on every line of a note, but the head itself can hold a newline or a carriage return: `greenlift: stranded: <repo>: ` takes the repository name from a directory name, and `greenlift: reap <slug>: ` takes a slug. A head with a line break splits each headed line, and the part after the break prints bare. Should the head be escaped (or its control characters replaced) before it is repeated?

## Look at

- `headed_lines` and `listed_lines` in `crates/greenlift/src/cli/programme/check.rs`.
- Its callers in `cli/programme/reap.rs`, `cli/programme/stranded/repository.rs` and `cli/programme/reclaim.rs` (LSP `findReferences`).
- The plan `docs/plans/2026-12-31-later-note-lines-keep-their-head.md`, Codex's finding.

## Answer looks like

A test with a head holding `\n` and one holding `\r` reads every printed line and finds each starting with the whole head on one line, or a note showing by test that no caller can pass such a head.
