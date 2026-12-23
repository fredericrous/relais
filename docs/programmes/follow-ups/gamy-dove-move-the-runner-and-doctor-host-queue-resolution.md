+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Move the runner and doctor host-queue resolution onto host_queue_for

## Question

Move `runner::engine::host_queue` and the `doctor` slot resolution onto `verify::host_queue_for`, so one function owns `shared_host_slots` and the sizing (found in the drive-only t24 architect review). The doc comment of `host_queue_for` also names `relais programme capacity`'s own `machine.toml` read as part of this follow-up, with `holds-until: 2027-01-31`.

## Look at

- `crates/relais/src/runner/engine.rs` (`host_queue`, line ~1381)
- `crates/greenlift-verify/src/verify/heavy.rs` (`host_queue_for`, with the comment naming this ticket)
- `crates/relais/src/cli/host_slots.rs` and the doctor's slot resolution

## Answer looks like

One owner of the `shared_host_slots` setting and sizing, used by the runner, `relais doctor` and `relais programme capacity`.

## Done when

- The runner and doctor call `host_queue_for`.
- The `holds-until` comment on `host_queue_for` is removed or updated.
- The repository's tests pass.
