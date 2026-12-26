+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The `greensummit/push-gate` status never posts on the PR head

## Question

Filed from [f156](f156-place-zero-on-admission-lock-miss.md)'s final answer (PR #1059). The `greensummit/push-gate` status never posted on PR #1059's head sha (031434048a24029d2c59d5e70d5a3eb01503bb53), so the session judged green from the checks alone and merged. Under `ci.mode-decides-green` a PR is green only when that status is success, and a missing status is never green, so the merge went against the rule. No workflow step visibly posts `greensummit/push-gate`. Which job should post it, and how is a missing gate status made to block the merge?

Seen again in [fleet-orchestrator t70](../fleet-orchestrator/t70-signalled-tick-leaves-at-once.md)'s final answer (PR #1403, 2026-12-25): relais declares `set mode rnd`, but none of its CI workflows posts `greensummit/push-gate`, so its PRs are judged on every check; that one waited about 28 minutes for the macOS job.

## Look at

- `greentopo rule ci.mode-decides-green`: the rule the merge broke.
- The `greensummit/push-gate` status on the head sha of PR #1059: `gh api repos/fredericrous/relais/commits/<sha>/statuses`.
- `.github/workflows/ci.yaml`: the step at lines 195-199 is `attest`, which decides whether `cargo test` may be skipped; no workflow step visibly posts the push-gate status. Whether the greensummit actions (`greenharness/greensummit@v2` at ci.yaml:197 and `greenharness/greensummit/sign` at ci.yaml:375) post it is not visible from the workflow.
- `merge-when-green`: it merges on the checks it reads; a missing gate status is not one of them, so the refusal has to live there or in branch protection.

## Answer looks like

A CI job that posts `greensummit/push-gate` on every PR head it ran for, and a merge that refuses while the status is absent (in `merge-when-green`, or as a required check, which is the person's call), both shown on a fresh PR read back with `gh api`.
