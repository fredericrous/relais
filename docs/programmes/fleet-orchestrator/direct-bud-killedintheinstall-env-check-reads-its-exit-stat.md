+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# KilledInTheInstall env check reads its exit status

## Question

In `KilledInTheInstall.revert` (`scripts/test_greenlift_cutover.py`), keep the result of `mac.attempt(["env"], timeout=30)` and assert `returncode == 0` before filtering its stdout, so a failed `env` cannot pass the check that no `cutover.OVERRIDES` variable leaks. A low finding of the final unix code review on [sheer-belfry](sheer-belfry-killedintheinstall-points-home-at-the-temporary.md) (greenlift PR #1807), left unfixed.

## Look at

- `scripts/test_greenlift_cutover.py`: `KilledInTheInstall.revert`, its `mac.attempt(["env"], timeout=30)` call.

## Answer looks like

A PR in which `revert` asserts the `env` result's `returncode == 0` before reading its stdout; the cutover tests pass.

## Resolution

gist: `KilledInTheInstall.revert` keeps the `env` result and asserts `returncode == 0` (stderr as the message) before filtering its stdout.

`scripts/test_greenlift_cutover.py` now fails at that assertion when `env` fails: with `env` swapped for `false`, both `revert` tests failed with `1 != 0`; with it restored, the 34 tests pass. Plan: `docs/plans/2026-12-31-env-check-reads-exit-status.md`.
