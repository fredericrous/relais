+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The stranded pass keeps its error causes

## Question

Implementation-review findings that lemon-cave (PRs #1387 and #1399) left
unfixed, all in the stranded pass:

- `live_claim` drops the claim-store error.
- Errors are flattened to `String`, and `read_again` picks the case by
  string prefix.
- A `git:` fetch failure lacks the fetch hint.
- `Forge::checks`, `gh_red` and `merged` drop their causes.
- `driven_slugs` prints notes only on `extra`, drops the `load_listed`
  error, and its `None` path is untested.

## Look at

- `greenlift-programme`'s `programme::stranded` and its forge module.
- `crates/relais/tests/programme_stranded.rs`.

## Answer looks like

- A typed error that keeps its source; `read_again` matches a variant, not
  a prefix.
- Each dropped cause above reaches the row's reason or stderr.
- A test for `driven_slugs`' `None` path.

## Resolution

gist: the stranded pass keeps each error's cause and prints it on stderr, and `read_again` matches a typed `ReadError`.

The five dropped causes reach stderr; classes, steps, exit codes, ledger,
events and the JSON rows are unchanged. Design, review and verification:
`docs/plans/2026-12-29-stranded-pass-error-causes.md`.
