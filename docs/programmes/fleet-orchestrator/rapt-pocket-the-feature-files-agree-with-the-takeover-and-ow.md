+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the feature files agree with the takeover and own the lease-fence paths

## Question

From jade-grouse (greenlift PR #1634): `features/share-state-between-nodes.md` Rule 5 and `work-programme-tickets` disagree with the new takeover and no-rebase behaviour. Bring them in line, and give an owning feature file to the new paths (`lease_fence.rs`, `lease-fence.ts`, `fx.ts`, `native.rs`, the README).

## Look at

- jade-grouse's Resolution and plan `docs/plans/2026-12-29-lapsed-lease-takeover.md`.

## Answer looks like

The change lands with a test or check that fails without it.
