+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# stranded and list print later lines of a multi-line note bare

## Question

Filed from the leftovers of [frank-rain](frank-rain-load-listed-notes-prefix-every-line-of-a-multi-l.md) (greenlift PR #1713, merged at 429e424, a reading of the code, not reproduced).

`load_listed` now prints every line of a multi-line note with the `greenlift: ` prefix. Three other paths still print `greenlift: {note}` once per note, so a multi-line note leaves its later lines bare: `resolve_dir` in `check.rs` (around line 379), `stranded.rs:156-157` and `list.rs:153-154`. Route each through the same per-line rule as `listed_lines` in `check.rs`, or `prefixed` in `drive/intake.rs`.

## Look at

In the greenlift repository (not in this checkout; the paths are as the source ticket names them, unverified here):

- `check.rs` (`cli/programme`): `resolve_dir`, and `listed_lines` as the rule to reuse.
- `stranded.rs` lines 156-157.
- `list.rs` lines 153-154.

## Answer looks like

A test with a multi-line note reads the lines printed by each of the three paths: every one starts with `greenlift: `, or the ticket shows by test that the text is one line on that path.

## Resolution

gist: every line of a listed or resolution note starts with `greenlift: `

`resolve_dir`, `stranded` and `list` now print their notes through the line rule of `load_listed` in `check.rs`. `next`, `reap` and `waits` had the same loop and go through it too; `waits` names the repository on the first line only. Two tests in `crates/greenlift/tests/programme_claims.rs` drive the built binary on a linked worktree whose name holds a newline. Plan: [listed notes share one line rule](../../plans/2026-12-30-listed-notes-share-one-line-rule.md).
