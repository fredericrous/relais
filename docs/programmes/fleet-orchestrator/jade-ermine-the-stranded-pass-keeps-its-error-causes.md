+++
type = "task"
mode = "afk"
status = "open"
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

## Handoff

2026-12-29, held. Run `run-663c68e9972f2-162d4` ended `budget_exhausted`:
the worker finished, then `pre-commit-cargo-test` used up the run's wall time.
Its candidate is on this branch (`27cb596091`), plus one by-hand split of the
row report (`c5cc0921e2`). The plan is
`docs/plans/2026-12-29-stranded-pass-error-causes.md`, panel done.

- Passed on the candidate, before the split: the `programme::stranded` library
  tests (119), the stranded and intake binary tests (36), `programme_drive`
  (96), `programme_stranded` (10), clippy. After the split: fmt and clippy of
  `greenlift`.
- The implementation review's verdicts are in the plan.
- Not done: its findings if any are open, the full test suite (CI), the plan's
  `--dry-run --format json` comparison with `main`, ticking the plan and this
  ticket's Resolution, the PR and the merge.
