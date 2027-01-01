+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: an error that ends a command, and the reclaim failure line, now escape control characters.

The print the ticket places in `outcome.rs` is `main`'s `greenlift: {e}` in `cli/mod.rs`. It goes through `ctx::ending_error`, which escapes every control character but tab and line breaks. The `--protocol` open failure prints the same way. `reclaim failed` is headed and escaped on every line, as the reclaim notes are. The rule is in `features/work-programme-tickets.md`.

Left as they are: the `<command>: <message>` refusal print (`cli/decision_record.rs`, `print_refusal_with`) stays raw, and a newline inside a quoted path still starts a bare line in an ending error.

Plan: `docs/plans/2027-01-01-ending-error-escapes-control-characters.md`.
