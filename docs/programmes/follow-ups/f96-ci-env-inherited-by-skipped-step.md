+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# greengate's commit lint warns on the CI env inherited by a skipped step

## Question

Filed from the relais inbox (2026-12-10, session fc1da841), from f50's final answer. The greengate commit lint warned on `.github/workflows/ci.yaml:177` on f50's tree: the `test` job's `suite` step is skipped by its `if:` (an attestation covers `pre-push-cargo-test` or `pre-push-cargo-test-linux`), but it still inherits the workflow-level `env:` from line 43. On the current tree line 177 is inside the cache step, so the lint's line may have moved. CI skips the step, so the warning may be a false positive. Should the env move onto the cargo steps that need it, should the `if:` be dropped, or should the warning stand as accepted?

## Look at

- `.github/workflows/ci.yaml`: the workflow-level `env:` at line 43 (`CARGO_TERM_COLOR`), which also covers the cargo steps of the `lint` job (lines 63-71), the `msrv` job (line 248) and the `audit` job (line 297); the `test` job's `suite` step at line 186, with its `if:` at line 187.
- `greengate list --json` for the commit-lint check id and its exact warning wording. `AGENTS.md` does not describe this lint.

## Answer looks like

Either the env moves onto every cargo step in the `lint`, `test`, `msrv` and `audit` jobs (or onto a job-level `env:` on each of those four jobs, if the lint accepts it), so the lint is clean and the skipped step inherits nothing, with CI still green; or a Resolution says why the inherited env on a skipped step is harmless and that the warning is accepted.

## Resolution

gist: the inherited `CARGO_TERM_COLOR` on a skipped step is harmless; the warning is accepted and `ci.yaml` stays as it is.

The workflow-level `env:` holds one variable, `CARGO_TERM_COLOR: always`, which only colours cargo's output. A step skipped by its `if:` runs no command, so it reads no variable and nothing in the run depends on it. The `lint`, `test`, `msrv` and `audit` jobs all want the same value, so moving it onto each cargo step (or four job-level blocks) would repeat it in many places and leave the skipped `suite` step inheriting it just the same at job level. Dropping the `if:` would run the suite twice where a signature already covers it (`ci.skip-needs-the-same-command`). The warning stands as accepted; I found no greengate check in `greengate list --json` that reports it, so it could not be reproduced here.
