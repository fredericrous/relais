+++
type = "task"
mode = "afk"
status = "open"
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
