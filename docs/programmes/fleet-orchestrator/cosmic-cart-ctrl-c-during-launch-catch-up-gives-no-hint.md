+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Ctrl-C during launch catch-up gives no hint

## Question

From honest-angel (PR #1733), filed by its fold. The first Ctrl-C during a
launch's catch-up gives no hint that it stops only after the current local
step, and a second Ctrl-C leaves the ticket's claim held.

## Look at

- `crates/greenlift-programme/src/programme/launch/catch_up.rs`.
- `crates/greenlift/src/cli/programme/launch.rs`, `catch_up_branches`.
- trim-bird (Ctrl-C on `drive` under a pseudo-terminal) for the drive's existing interrupt handling.

## Answer looks like

The first Ctrl-C prints that the launch stops after the current step, and a
second one releases the claim it took (or the launch never leaves it held),
with a test that fails without the change.

## Resolution

gist: a Ctrl-C during a launch's catch-up is said at once and always ends with the claim released, however often it is repeated

`greenlift programme launch` defers SIGINT and SIGTERM from just before the
claim moves until the session is started. The first signal prints at once that
the launch stops after this step and then releases any claim taken; a repeat is
recorded and kills nothing. The launch then releases the claim, removes its
record and exits 130 or 143. A second signal waits for the git step under way
instead of leaving it (`decided-by: agent (ADR-0080)`, in the plan's Decision
log).

The tests are in `crates/greenlift/tests/programme_launch.rs`; six of the seven
new ones fail on the code before the change. Plan:
`docs/plans/2026-12-31-ctrl-c-during-launch-catch-up.md`.
