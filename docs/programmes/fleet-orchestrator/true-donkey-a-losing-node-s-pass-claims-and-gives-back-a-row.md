+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: `renew` answers `Lost` without a claim when the row it already read names another node's session, so the owner's renewal never meets a passing claim.

Settled by a change to the pass, not beside jade-grouse: that ticket is
blocked, and the check reads the row, so a takeover that rewrites the row keeps
it right. On the claim path, `renew` (`crates/greenlift/src/shared_state/tick.rs`)
checks the row it read first: when it names a session another node launched,
other than the renewing one, it answers `Lost` naming that session and makes no
claim and no release. The check after the claim stays, for a row that changed
in between. Under a task scope, or while a hand-over holds a row it has not yet
written, `lease lost` now names the row's session rather than the hold's
holder. decided-by: agent (ADR-0080).

Tests on a `FakeState` in `crates/greenlift/tests/fleet_claim.rs`: the owner
renewing in that moment is not answered `Lost` (it failed before the fix with
`Lost`), the losing pass leaves a lapsed or released row unchanged, a row taken
between the read and the claim is given back, and a row naming this session
under another node is claimed and rewritten. Plan:
`docs/plans/2026-12-29-renew-claims-no-peers-row.md`.
