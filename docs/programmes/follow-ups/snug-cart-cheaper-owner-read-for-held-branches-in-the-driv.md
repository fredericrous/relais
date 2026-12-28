+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Cheaper owner read for held branches in the drive

## Question

While a `finish` event's branch is held, every drive pass reads
`greenbelay board --repo relais --since 14d --json` for the owner check. That
read takes about 33 s for relais, and it repeats on every pass. Is there a
cheaper owner read, or a short cache for held branches, that avoids it?

Filed from the answer of ticket quirky-kitten (PR #1579), as its leftover.

## Look at

- `crates/greenlift/src/cli/programme/drive/read.rs`: `MapReads::board`, the read.
- `crates/greenlift-programme/src/programme/stranded/board.rs`: `judge_owner()`, what the owner check needs.
- `docs/plans/2026-12-28-finish-run-asks-owner.md`: the bounded board reads and the 33 s measurement.

## Answer looks like

A owner read that costs well under 33 s, or a cache for held branches with a
short expiry, decided with the cost of a stale owner in one line. The drive's
owner decision must not change: a live or unknown owner still leaves the event
pending.

## Done when

- A pass over a held branch no longer waits on the full board read each time, or the measured cost stays and the reason is recorded.
- The `judge_owner()` tests still pass, including the live-owner case that starts no run.
