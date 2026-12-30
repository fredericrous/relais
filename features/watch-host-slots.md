---
id: watch-host-slots
code:
  - crates/greenlift/src/cli/event_runs.rs
  - crates/greenlift/src/cli/host_slots.rs
  - crates/greenlift/src/cli/slots/
  - crates/greenlift-view/src/tui/
  - crates/greenlift/src/cli/stdout.rs
  - crates/greenlift/src/cli/outcome.rs:Sighup
  - crates/greenlift/tests/slots_once.rs
---
# Watch the host's slots

## Scenarios

### cli:greenlift slots

**Trigger.** A person asks who holds the host's slots and what waits behind them.
**Outcome.** One block per slot pool shows the holders with their age and the waiting jobs in order, live on a terminal and as one plain frame otherwise.

## Rules

- The viewer only reads: it writes nothing to the slot directory and never waits for the admission lock.
- A failed read keeps the last frame marked stale; with no usable first read `--once` exits 1 with the cause, never a frame that reads "no holders".
- While a slot is free, the page says why it is shut (load or ramp) when it is; the reason survives a screen too short for the queue.
- The page counts the cargo commands running outside the slots, and leaves the count out, never zero, when it cannot tell.
- The page's first row counts the live event model runs against their host cap, as the drive counts them; a record that cannot be read is said beside the count, and the row is left out, never zero, when the count is unknown.
- Under it a row counts the live ticket sessions against the host session cap, the count `programme capacity` uses, which is what `programme holders` lists less the sessions launched into a cluster actor, plus each launched session that still runs with no claim; it says when the count is over the cap, and says it is not counted, never zero, when the claims cannot be read.
- A slow or hung process listing neither hides nor freezes the event-run row.
- A holder's age counts from its grant; time spent queued is said apart.
- A frame is never told by colour alone, and `NO_COLOR` removes colour, bold and dim.
- Exit status: 0, 1 on a runtime failure, 2 on usage, 128 plus the signal number on a signal; a closed output pipe ends quietly.

## Notes

The full-screen shell in `crates/greenlift-view/src/tui/` is shared with `greenlift programme graph`, which keeps its output unchanged.

After, per Scenario (the source of `depends_on`):

- `cli:greenlift slots`: -
