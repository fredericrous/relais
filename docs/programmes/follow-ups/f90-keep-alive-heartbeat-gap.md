+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A running check's failed heartbeat is silent, and a cancelled queued beat goes unread

## Question

Filed from the relais inbox (2026-12-10, session a81b4456), from f45's Resolution. `Admitted::keep_alive` still drops a failed or `known: false` lease heartbeat with `let _ =` while a check runs. f45 closed that gap for the queued host-slot wait only. A queued beat answering `cancelled: true` is also unread. Should either warn once per wait, or end the wait?

## Look at

- `crates/greenlift-verify/src/verify/heavy.rs`, `Admitted::keep_alive` (around line 1599): `let _ = gate.heartbeat(&self.id)`.
- The same file, `mod slots`, `take`: the queued-wait `pause` closure f45 changed, which warns once per wait on a failed beat. Reuse its shape.
- `crates/greenlift-verify/src/verify/heavy/tests.rs`: the f45 tests for the queued wait.

## Answer looks like

Either a running check's failed beat warns once per run in the way f45's queued wait does, with a test, and a `cancelled: true` beat is decided the same way; or a Resolution says why the running check's beat stays silent and what settles it.

## Handoff

held: relaunch refused. `relais programme claim follow-ups f90-keep-alive-heartbeat-gap` answered "follow-ups is driven by the tick; set `pause` in map.md to drive by hand". The earlier branch only filed the ticket (PR #882); `Admitted::keep_alive` still drops the beat with `let _ =`, so the work is open. The tick drive should pick it up; the person can set `pause` to take it by hand.
