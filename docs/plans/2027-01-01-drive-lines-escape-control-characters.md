---
status: done
branch: prog/fleet-orchestrator/steely-badger-drive-pass-lines-escape-control-characters-in-no
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/steely-badger-drive-pass-lines-escape-control-characters-in-no
---
# Drive lines escape control characters

## Goal

The drive pass prints note bodies and errors on stderr. An ESC or a tab in a quoted path reaches the terminal raw. Each line the drive pass prints has its control characters escaped through `holders::escaped`, as `headed_lines` in `check.rs` does.

## Non-goals

Other printers of the drive; the `\n` and `\r` splits stay as they are.

## Code review

- relais: none — a one-function escape, covered by implementation-review and a test

## Behaviour

`under` escapes each split line, and the head. `headed_lines` (pass.rs) escapes its unheaded fallback too, keeping its line as one line.

## Phases

- [x] Phase 1 — escape in `under` and `headed_lines`, with a test: `crates/greenlift/src/cli/programme/drive/pass.rs`

## Verification

`cargo test -p greenlift` on the pass tests: a body holding ESC and a tab finds both escaped in every line of `drive_lines`, `drive_warning_lines`, `map_lines`, `map_warning_lines` and `headed_lines`.

## Observed

`cargo test -p greenlift pass::` green, including the new test: ESC and tab escaped on every line of the five printers; a slug head with ESC escaped; the unheaded fallback stays one line (rerun after the review fixes, green).

## Implementation review

- implementation-review: round 1 approve-with-changes, 4 fixed (head escaped, fallback one line, test, comment); Delta approve-with-changes, feature rule and change note added.
