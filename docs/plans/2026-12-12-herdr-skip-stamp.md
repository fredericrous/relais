---
status: approved
branch: prog/fleet-orchestrator/t38-herdr-skip-stamp
repos: [relais]
ticket: relais:fleet-orchestrator/t38-herdr-skip-stamp
---
# A hung herdr costs a tick one wait, not one per launch

## Non-goals

No change to the 3 s / 6 s cuts, pane layout or the cause log line.

## Goal

After a herdr failure, the tick's later launches skip herdr at once.

## Phases

1. In `crates/relais/src/programme/herdr.rs` add `skip_stamped` and
   `stamp_skip` over `<watch dir>/herdr-skip` (unix seconds). In
   `cli/programme/launch.rs` `open_viewer_with`: when the stamp is under 55 s
   old, return before any herdr call; when herdr was found but `open` failed,
   write the stamp. A herdr that is not installed writes none.
   Test: a fake herdr that hangs, three launches, one call, under 6 s.

## Verification

`cargo test -p relais herdr` and `cargo test -p relais viewer`.
