+++
type = "task"
mode = "afk"
status = "open"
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
