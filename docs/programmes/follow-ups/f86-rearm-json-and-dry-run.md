+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `rearm --json` prints one shape, and `--dry-run` takes no lock

## Question

Two medium review findings were left open when fleet-orchestrator t36
(#862) added `relais programme rearm`:

1. `--json` mixes two object shapes in one output, so a reader has to tell
   them apart by their keys.
2. `--dry-run` takes the drive lock of each programme, so a dry run waits
   on, or holds up, a live pass though it writes nothing.

Can `--json` print one shape (one object per event, or one envelope with
the events and the skipped programmes), and can `--dry-run` read
`events.json` without the lock, saying that its list may be stale?

## Look at

- The `rearm` command in `crates/relais/src/programme/` (t36's diff, #862)
  and its tests in `crates/relais/tests/programme_drive.rs`.
- The review findings on #862.
- How other `programme` subcommands shape `--json` (`frontier`, `watch`).

## Answer looks like

One documented `--json` shape, with a test that parses it for a run that
re-arms events and one that skips a locked programme. `--dry-run` does not
take the lock, with a test that runs it while a lock is held.
