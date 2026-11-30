+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A first settle answered Unknown is pinned and logged

## Question

An-t28 and an-t36 reviews (2026-11-26): in `runner/launch.rs` `settle_with_retry`, a first settle answered `Unknown` stays `Confirmed` and logs nothing; the `tries > 1` guard that keeps it so is pinned by no test. Should a `FaultyGate` test pin that no `gate_settle_unconfirmed` row is written, and should one log line let an operator tell a forgotten dispatch from a normal settle?

## Look at

- `crates/relais/src/runner/launch.rs`: `settle_with_retry` and its `tries > 1` guard.
- The existing `FaultyGate` tests beside it.

## Answer looks like

A test that fails when the `tries > 1` guard is removed, and either one log line on the Unknown-first path or a Resolution that says why the silence is right.
