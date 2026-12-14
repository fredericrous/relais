+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Is the `lint` job a required status check on main?

## Question

Filed from f111's session's final answer (PR #963). f111's Resolution says a break in the conformance build files fails "before merge", because the `conformance` check runs in `make lint` and in CI's `lint` job. That holds only if the `lint (fmt, clippy -D warnings)` check is required on `main` in branch protection; otherwise a red run does not block a merge. The session did not check this. Is it required, and if not, should it be?

## Look at

- The branch protection rule for `main` on the relais repository, read with `gh api repos/fredericrous/relais/branches/main/protection` (or the rulesets endpoint if the repository uses rulesets).
- The `lint` job and its conformance step in `.github/workflows/ci.yaml`, and the `lint` line in the Makefile.

## Answer looks like

A written finding: the `lint` check is required, so f111's "fails before merge" stands; or it is not, and a ticket to make it required (or the Resolution's wording is corrected to say what does block the merge).

## Resolution

gist: `main` has no branch protection and no rulesets, so `lint` is not a required check and f111's "fails before merge" holds only by convention.

Read on 2026-12-14: `gh api repos/fredericrous/relais/branches/main/protection` returns 404 "Branch not protected", and `repos/fredericrous/relais/rulesets` returns `[]`. The `lint (fmt, clippy -D warnings)` job (`ci.yaml`) runs the conformance-alone step and `make lint` runs the same, but nothing in GitHub stops a merge on a red run. What blocks in practice is the `merge-when-green` skill, which polls checks before merging. A person merging by hand is not stopped.

Making it required is a repository-settings change (outward-facing), so it is filed, not done: [f181](f181-require-lint-check-on-main.md). Until it lands, read f111's wording as "fails before merge when merged through `merge-when-green`".

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f153-lint-required-status-check-on-main.md
