+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: already done on main: #622 pins the `tries > 1` guard with a `FaultyGate` test, and #636 logs a first `Unknown` settle.

Both halves of the question landed before this ticket was worked:

- The test: `a_first_settle_answered_unknown_stays_confirmed`, in
  `crates/relais/src/runner/tests/mod.rs` (#622, `Fault::SettleUnknownFirst`).
  It asserts that the coordinator is asked once, that nothing is booked, and that no
  `gate_settle_unconfirmed` or `gate_settle_failed` row is written.
  Checked on 2026-12-10: removing the `tries > 1` guard in `settle_with_retry`
  makes the test fail on the unconfirmed assertion. The recorded decisions
  were `["baseline_deferred", "gate_settle_unconfirmed", "accept"]`.
- The log line: the first `Unknown` returns `SettleTaken::UnknownFirst` (#636).
  The runner writes one stderr line, `unknown_first_line`, which names the dispatch
  and `relais coordinator status` and carries no `dropped_micros=`. It also emits one
  `gate_settle_unknown_first` decision. Both are pinned: the test above
  counts exactly one decision, and
  `the_first_unknown_line_names_the_dispatch_and_stays_off_the_counter`
  checks the line. An operator can therefore tell a forgotten dispatch from
  a normal settle.

No code change.
