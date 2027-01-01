+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# drive helpers outside drive print unprefixed continuation lines

## Question

Filed from the leftovers of [tiny-falcon](tiny-falcon-drive-eprintln-calls-prefix-every-line-of-multi.md) (PR #1728, merged as 67cfa65db7; the Resolution's "Not covered" list, not reproduced).

The drive's own stderr sites now head every line through `cli/programme/drive/pass.rs`. Two helpers that print during a drive still do not: `cli/programme/capacity.rs` and `warn_unreadable_want`. A multi-line text from either leaves its later lines without the `greenlift: ` prefix. Route each through the same head functions, or show by test that its text is one line on that path.

## Look at

- `crates/relais/src/cli/programme/capacity.rs`: its `eprintln!` calls.
- `warn_unreadable_want`: find it with LSP `workspaceSymbol`, and check its callers.
- `crates/relais/src/cli/programme/drive/pass.rs`: the head functions to reuse.

## Answer looks like

A test through the binary with a multi-line text from each helper reads the printed lines: every one starts with `greenlift: `, or the ticket shows by test that the text is one line on that path.

## Resolution

gist: every stderr line of `programme/capacity.rs`, `warn_unreadable_want` included, carries the `greenlift: ` head, also when its text spans lines

Plan `docs/plans/2026-12-30-capacity-stderr-lines-prefixed.md`.
`capacity.rs` prints only through the drive's head functions in `crates/greenlift/src/cli/programme/drive/pass.rs`, which keep the closed-stderr-safe `say`; a text whose later lines already hold the head gets it once.
Tests through the binary, for `programme capacity` and for a drive pass, feed a `machine.toml` that does not parse and an unreadable want record under a path holding a newline: every printed line is headed.

Not covered: `crates/greenlift/src/cli/programme/host_place.rs` prints the same `machine.toml` warning with its later lines bare during a ticket launch.
