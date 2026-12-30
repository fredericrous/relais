+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a_probe_answers_on_a_listener_and_fails_on_a_closed_port red on macos-15-intel since 977b91e

## Question

Filed from the leftovers of [dusty-anvil](../fleet-orchestrator/dusty-anvil-a-launched-ticket-session-s-own-claim-refresh-is.md)'s session. main is red since `977b91e` on `test-macos-15-intel`, in `a_probe_answers_on_a_listener_and_fails_on_a_closed_port`. That merge changed only docs, so the test is probably flaky. Find the cause and make the test deterministic (or fix the code).

## Look at

- The failing job's log on main at `977b91e`, and the test's port and timeout handling.
- Open flake tickets such as [brisk-sand](brisk-sand-confirm-greenlift-test-macos-15-intel-on-main-at.md).

## Answer looks like

The cause named with evidence, a fix, and the test green on `test-macos-15-intel`.
