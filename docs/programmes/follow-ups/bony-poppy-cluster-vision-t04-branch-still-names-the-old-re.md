+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# cluster-vision t04 branch still names the old relais CI path

## Question

Filed from the answer of [sharp-hazel](../relais-modularise/sharp-hazel-consumers-repoint-uses-lines-to-greenharness-gre.md) (greenlift#1596). The unpushed-PR branch `prog/rnd-ci-rollout/t04-migrate-go-github` in cluster-vision has `uses: fredericrous/relais/.github/actions/main-tests@000…0` at `.github/workflows/ci.yaml:566`. Merged as it is, it brings the old name back, after the other 12 consumers were repointed. Repoint it to `greenharness/greenlift`, pinned to `1d7f0fc4` (the SHA the other 7 use) or a newer one on greenlift's main, on that branch.

## Look at

- The seven merged consumer PRs, which use `greenharness/greenlift/.github/actions/main-tests@1d7f0fc4`.
- The branch's own `rnd-ci-rollout` plan: it names the branch's owner; this ticket does not change its scope.

## Answer looks like

- `grep -rn 'fredericrous/relais' .github/` on that branch finds nothing.
- The `main-tests` line at `ci.yaml:566` reads `greenharness/greenlift/.github/actions/main-tests@<sha>`, with the same SHA as the merged consumers or a newer one that exists on greenlift's main.
- The branch's CI is green on the new line, or the change is pushed to the branch for its owner to merge.
