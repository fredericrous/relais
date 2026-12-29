+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A verified push gate skipped the PR's Linux and Windows tests

## Question

PR #1634 merged with four `fleet_claim.rs` tests that then failed on
Ubuntu and Windows on every push to main (fixed by PR #1643). Its PR run
52565111807 skipped every job, `test (${{ matrix.os }})` included, because
`greensummit/push-gate` passed with "push gate verified on this tree". A gate
verified on this Mac cannot cover the Linux and Windows test legs
(`ci.platform-bound-checks-stay-strict`), so the PR was judged green without
any test run on those platforms. Which step lets a verified push gate skip the
platform-bound test jobs, and how do those jobs keep running on the PR?

## Look at

- `gh pr checks 1634`: every job `skipping`, only the push-gate passes.
- `.github/workflows/ci.yaml`: the `mode` job and the conditions the other
  jobs read from it.
- `greentopo rule ci.platform-bound-checks-stay-strict` and
  `greentopo rule ci.mode-decides-green`.
- [f63](f63-attested-skip-never-covers-cargo-test.md) and
  [f232](f232-push-gate-status-not-on-head.md), on the same gate.

## Answer looks like

A merged PR after which a PR whose push gate verified still runs the Linux
and Windows test legs, shown on a PR's checks.

Filed by the fold of quirky-button (PR #1643), from its Resolution ("why
#1634 merged with them red").
