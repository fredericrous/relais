# Full reviews (reference): Slot wait: heartbeat warning and pre-join row

Reviews of [2026-12-10-slot-wait-heartbeat-prejoin-row.md](2026-12-10-slot-wait-heartbeat-prejoin-row.md).

## Round 1 (body 018a24f3acf0, 648 words)

- **backend** (sonnet, 38k, 50 s): approve-with-changes.
  1. medium, accepted: nothing drives a failing beat in `Recording`; also assert `Cancelled` and 3 heartbeats.
  2. medium, accepted: "every test passes" is not an observable check.
  3. low, accepted: `io_error` does not tell pre-join from a post-join poll failure.
  4. low, accepted: each later heavy command writes its own pre-join row; readers filter on `end`.
- **lang:rust** (sonnet, 56k, 61 s): approve-with-changes.
  1. medium, accepted (merged with backend#1): name the heartbeat switch, shaped like `refusing_bind`.
  2. medium, accepted: the cancel test writes no `events.jsonl`; add `Events::for_run_on`.
  3. low, accepted: decision-log line that `cancelled: true` stays unread.
- **tui** (sonnet, 21k, 25 s): approve-with-changes.
  1. medium, accepted: one text for both causes was wrong for `known: false`; split it.
  2. medium, accepted: name `relais doctor`.
  3. low, accepted with 1: the line is long.
  4. low, accepted: the stderr line is not tested; say events-only.
- **unix** (sonnet, 20k, 22 s): approve-with-changes.
  1. low, accepted: `eprintln!` panics on EPIPE inside the wait; use `let _ = writeln!`.
  2. low, rejected: assert no `\n` in the detail; the fixture error has none, so it proves nothing.

## Round 2 (body d59e3d610a67, 855 words)

- **lang:rust** (sonnet, 59k, 8 s): approve-with-changes; 1–3 resolved.
  4. low, carried into implementation: the switch answers after `self.note`, or the 3 heartbeats are not counted.
- **backend** (sonnet, 45k, 17 s): approve-with-changes; 1–4 resolved.
  5. low, carried (same as lang:rust#4).
  6. medium, carried: Verification entry 4 must name the cancel test's added check too.
  7. medium, carried: seat unix as a code-review profile (stderr write); run as an extra profile at F4b.
  8. low, carried: `host_slots_off` keeps `eprintln!` before the pre-join row.
- **unix** (sonnet, 23k, 11 s): approve-with-changes; 1 resolved, 2 withdrawn.
  3. low, carried: give `host_slots_off` the same `writeln!` write (fixes backend#8 too).
- **tui** (sonnet, 25k, 17 s): approve; 1, 2, 4 resolved.
  3. low, carried: shorten both texts to at most 160 characters with the prefix.
  5. low, carried: quote the message texts, not inline code with nested backticks.

codex: not run (programme ticket session).
