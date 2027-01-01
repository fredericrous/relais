+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# an error that ends a command escapes control characters

## Question


Filed from the leftovers of [nutmeg-bison](nutmeg-bison-note-bodies-escape-control-characters.md) (greenlift PR #1874, merged as 3c9e1b754d).

An error that ends a command prints raw. Reproduced with `greenlift programme reap --all --root <missing path holding an ESC>`: the print in `crates/greenlift/src/cli/outcome.rs`, around line 276, carries the ESC to the terminal. `greenlift: reclaim failed: <error>` in `crates/greenlift/src/cli/programme/reclaim.rs`, line 197, has the same gap (found by reading). The open [plucky-jar](plucky-jar-reap-path-prints-escape-control-characters.md) and [stern-stork](../follow-ups/stern-stork-origin-exit-failure-message-escapes-control-char.md) name other prints.

## Look at

- `outcome.rs` around line 276 and `reclaim.rs` line 197.
- `holders::escaped`.

## Answer looks like

A test runs `programme reap --all --root` on a missing path holding an ESC and finds no raw ESC on stderr; the reclaim failure line escapes its error the same way.
