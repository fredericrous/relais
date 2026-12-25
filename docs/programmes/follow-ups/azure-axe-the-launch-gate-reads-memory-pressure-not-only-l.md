+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The launch gate reads memory pressure, not only load

## Question

Every path that starts a ticket session (the drive, `relais programme launch`
and `relaunch`) and the drive's event model runs ask the host's caps and the
1-minute load first (ADR-0021, ADR-0022, ADR-0024). None asks about memory. On
2026-12-23 about 15:20 this Mac (12 threads, 32 GB) had 15 of 16 GB of swap in
use and still reading back, with 15 ticket sessions up. The person then asked
for an admission rule based on measured facts: queue, memory and swap, idle
CPU, disk; never the load average.

The next day the person set the cap (slot cap + 2) and the stop while load
shuts the slots, so most of that request is answered or replaced. What is
left: should a launch also be held back while the OS reports memory pressure?
greengate's slots already use that reading to guard the second slot.

Decide it, and if yes, build it: the levels that hold a launch back, and what
an unreadable level does (ADR-0021 and ADR-0022 let an unreadable load hold
nothing back).

## Look at

- `judge_load`, `read_load_gate` and `HostNow` in
  `crates/relais/src/cli/programme/capacity.rs`; `LoadGate` and `judge` in
  `crates/greenlift-programme/src/programme/capacity.rs`.
- `load_gate` in `crates/relais/src/cli/slots/mod.rs`, which computes the gate,
  and `crates/relais/src/cli/programme/host_place.rs`, which `launch` and
  `relaunch` go through (ADR-0024, refusal `load_high`).
- greengate `crates/greenharness-slots/src/memory.rs` and the Admission part
  of its `docs/host-slots.md` (macOS `kern.memorystatus_vm_pressure_level`,
  Linux `/proc/pressure/memory`). Check that the released crate has it and
  what it exports: relais locks `greenharness-slots` 6.13.0.
- greengate follow-ups `obtuse-zephyr` (CPU busy share and memory pressure in
  the slot journal). Until it ships there is no figure to judge an idle-CPU
  rule by, so CPU is out of scope here. Its memory field would help choose the
  levels, but this ticket does not wait for it: the OS levels are enough to
  start with.
- [umber-mirror](../fleet-orchestrator/umber-mirror-one-session-cap-for-the-host-a-factory-lane-firs.md)
  and [mighty-flurry](mighty-flurry-cap-concurrent-headless-runs-by-load-and-find-wh.md).

This ticket replaces fleet-orchestrator `curly-fudge`, written on 2026-12-23
on the local branch `docs/file-admission-ticket` (9bf7bfef23) and never
merged. Its host-wide count shipped with umber-mirror, its disk budget existed
already, and its idle-CPU reading waits as above.

## Answer looks like

- A decision with its reason, as an amendment to ADR-0022 if the gate changes.
- If built: a test in which memory pressure holds back a ticket session and an
  event run while the load is low, one in which a refused `relaunch` names the
  memory reading, and one for an unreadable level.
- The refusal names the memory reading, in `pass.log` and in
  `relais programme capacity`.
