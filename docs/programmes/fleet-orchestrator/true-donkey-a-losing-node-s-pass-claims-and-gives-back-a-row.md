+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a losing node's pass claims and gives back a row the owner may renew

## Question


After a `Lost`, each later pass by the losing node briefly claims the row and
gives it back. If the row's own session renews in that moment, it is told
`Lost` once. Settle this beside
[jade-grouse](jade-grouse-a-lapsed-lease-is-taken-over-and-the-old-session.md)
(its takeover covers the same row), or by a change to the pass.

Filed by the fold of flat-candle (PR #1594), from its leftovers.

## Look at

- `crates/greenlift/src/shared_state/tick.rs`: the claim path and `renew`.

## Answer looks like

A test on a `FakeState`: the owner's renewal in that moment is not answered
`Lost`, or the pass no longer claims a row another node's session holds.
