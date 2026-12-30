---
status: approved
branch: prog/fleet-orchestrator/frank-rain-load-listed-notes-prefix-every-line-of-a-multi-l
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/frank-rain-load-listed-notes-prefix-every-line-of-a-multi-l
---
# load_listed prefixes every line of a note

## Goal

`load_listed` printed each note as `greenlift: {note}`, so a multi-line note
(git's stderr, a path) left its later lines bare. Every printed line gets the
prefix.

## Plan

1. In `cli/programme/check.rs`, add `listed_lines(notes) -> Vec<String>` that
   splits each note on `\n` and `\r`, drops blank lines and prefixes each with
   `greenlift: ` (the same rule as `prefixed` of `drive/intake.rs`, which also
   carries a map slug that this path has none of). `load_listed` prints them.
2. A unit test: a multi-line note and a `\r` note give lines that all start
   with `greenlift: `; a one-line note is unchanged.

## Code review

backend, lang:rust
