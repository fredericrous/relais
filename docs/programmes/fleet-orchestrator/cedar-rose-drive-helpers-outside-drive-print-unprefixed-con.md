+++
type = "task"
mode = "afk"
status = "open"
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

## Handoff

2026-12-31, held. relais run `run-663e18f57f1b1-6ddb` ended
`budget_exhausted`: its 855 s of work left too little wall time, and the
4007 s of verification was spent mostly queued for a host slot. Its candidate
is committed on this branch.

Checked by hand on that candidate, all passing: `cargo fmt --all --check`;
`cargo test -p greenlift` for `--test programme_capacity` (34),
`--test programme_drive` (122) and `--bin greenlift -- programme::` (531);
`cargo clippy -p greenlift --all-targets -- -D warnings`.

Not done: the full `cargo test`, `make lint-windows`, implementation-review and
the declared profiles (backend, lang:rust, unix), the Resolution, the PR and
the merge. Next: continue at worktree-task F2 in this branch's worktree.
