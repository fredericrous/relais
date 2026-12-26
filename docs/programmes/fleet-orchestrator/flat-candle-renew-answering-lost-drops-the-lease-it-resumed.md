+++
type = "task"
mode = "afk"
status = "open"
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
