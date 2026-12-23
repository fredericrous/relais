+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Slots page keeps its last good read

## Question

Under a long queue `relais slots` read `state unknown` in 4 of 25 reads (load
about 530, 17 waiting, 2026-12-23), because the admission lock was busy at that
moment. The live page then drops its reason and outside rows for one refresh,
so the rows jump. How should the page stay steady without waiting for the lock?

## Look at

- `crates/relais/src/cli/slots/mod.rs` (`read_pool`) and `live.rs`
- `features/watch-host-slots.md`: the page never waits for the admission lock
- `docs/plans/2026-12-23-slots-page-says-why.md`, Outcome

## Answer looks like

One busy read no longer changes the live page's layout: it keeps the last good
read for a short, stated time, then says `state unknown`. A test covers a busy
read between two good ones, and one that stays busy past that time.
