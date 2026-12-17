+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Replay a recorded answer through the `Done` fold brief

## Question

The leftovers rule (PR #1113, plan `2026-12-16-drive-leaves-nothing-for-person`)
names a live check: "replay the t65 answer through the `Done` fold brief".
No relais command does that. `relais programme drive --dry-run` only reports
what the next pass would run (on 2026-12-16 it named a `done` fold of another
session, not t65), and `mcp__relais__replay` replays a task run, not a fold.
So the check could only be done by hand, once, and cannot be repeated when the
brief changes or the tick's model changes.

Should there be a read-only command that takes a recorded `DONE` or `HELD`
answer (a run directory under `drive/*/runs/`, or a result file) and the map it
belongs to, builds the `Done` fold brief exactly as the drive would, and prints
the brief and, with a flag, the model's fold output (its filed tickets, its
`left:` line), writing nothing to the map, `events.jsonl` or any repository?

## Look at

- `crates/relais/src/cli/programme/drive.rs` (`Said`, the `Done` brief,
  `parse_left`) and the behavioral replay fixtures from #1113.
- `drive --dry-run`'s output path, which already builds a plan without writing.
- homelab t65 (`docs/programmes/follow-ups/t65-cluster-vars-narrow-copies.md`),
  whose answer left a list for the person and is the live check's input.

## Answer looks like

A Resolution with the command's shape and a decision on whether it runs the
model or only prints the brief. A test where a recorded answer with a leftover
before the 6,000-character cutoff yields a brief that names the full source
and the leftovers rule. A first run on the t65 answer, its `left:` line and
the ticket ids it would file recorded in the Resolution; the leftovers rule's
live check closed with that run.
