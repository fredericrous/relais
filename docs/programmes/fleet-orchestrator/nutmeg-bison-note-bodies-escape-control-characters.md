+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# note bodies escape control characters

## Question

Filed from the leftovers of [inland-nest](inland-nest-a-head-holding-a-newline-splits-a-headed-note-li.md) (greenlift PR #1835, merged as e514068cf1).

`headed_lines(head, notes)` escapes the head's control characters but only splits the note bodies on `\n` and `\r`; it does not escape the other control characters in them. An ESC inside a quoted path in a note body still reaches the terminal raw. Escape the remaining control characters of each note line too.

## Look at

- `headed_lines` and `listed_lines` in `crates/greenlift/src/cli/programme/check.rs`, and `holders::escaped`.
- The note sources that quote a path (reap, stranded, plan-holder, reclaim).

## Answer looks like

A test with a note body holding an ESC (and a tab or another C0 character) finds it escaped in every printed line, while the `\n` and `\r` splits still head each line.

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/nutmeg-bison-note-bodies-escape-control-characters.md

gist: `headed_lines` escapes the control characters of each note line after the split, so an ESC or a tab quoted in a note no longer reaches the terminal raw.

Each line of a note goes through `holders::escaped` after the `\n` and `\r` split and the blank-line filter, so the splits still head each line. A tab is escaped too, the one git indents a path list with included. `control_characters_of_a_note_line_are_escaped` covers ESC, tab and BEL through `headed_lines` and `listed_lines`, and fails without the escape. Plan: `docs/plans/2027-01-01-note-bodies-escape-control-characters.md`.
