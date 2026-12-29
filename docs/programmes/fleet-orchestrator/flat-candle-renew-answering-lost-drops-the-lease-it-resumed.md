+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# renew answering Lost drops the lease it resumed

## Question

When `renew` answers `Lost` because the row names another node's session, it
still keeps the lease it just resumed. Drop that lease on `Lost`. There is also
no test for a lapsed row held by another node. Needed before any node goes
`external`.

Filed by the fold of homey-quill (PR #1491), from its leftovers (second implementation-review round).

## Look at

- `crates/greenlift/src/shared_state/tick.rs`: `renew`.
- [jade-grouse](jade-grouse-a-lapsed-lease-is-taken-over-and-the-old-session.md), the takeover beside it.

## Answer looks like

Tests on a `FakeState`: `renew` on another node's row answers `Lost` and
holds no lease afterwards; a lapsed row of another node is covered.

## Resolution

gist: `renew` gives the resumed lease back before it answers `Lost`.

`renew` (`crates/greenlift/src/shared_state/tick.rs`) calls `give_back_lease` on
the resumed path too, as the claim path already did. Under a task scope the
hold stays with the task. A give-back that fails is printed, the answer stays
`Lost`, and the next `renew` tries again. Tests in
`crates/greenlift/tests/fleet_claim.rs`, on a `FakeState`: a resumed hold, live
and lapsed, is gone after `Lost` and the row's session can renew; a failed
give-back still answers `Lost`; a lapsed row of another node answers `Lost` and
holds nothing. Plan:
[renew drops lost lease](../../plans/2026-12-29-renew-drops-lost-lease.md).
