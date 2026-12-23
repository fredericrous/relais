+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenspotter"]
+++
# A staged rename or deletion widens check PATH to the whole tree

## Question

greenspotter: a staged rename or deletion widens `check PATH` to the whole tree, so a Rust-only commit can be refused for a TypeScript cycle elsewhere. Consider scoping the widening to the language of the removed file.

## Look at

- greenspotter's `check PATH` widening for renames and deletions

## Answer looks like

A decision: scope the widening to the removed file's language, or keep it and say why.

## Done when

- The decision is recorded, with a test when the scope changes.
