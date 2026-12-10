# Full reviews: Baseline retry test: host room

All seats ran on sonnet.

## Round 1 (body 12ccb270a52f)

- **backend**, approve-with-changes (24k tokens, 31 s).
  1. [high] Nothing proves the widened test is not vacuous: add a mutant
     that leaves the base's time in work → red `Work`. Accepted.
  2. [medium] The margin is not measured: record the work spent before the
     base at 0.6 and 0.9 s/call, and the per-call cost at which 15 s runs
     out. Accepted.
  3. [low] Add ADR-0015 to `adrs`. Accepted.
- **lang:rust**, approve-with-changes (26k tokens, 35 s).
  1. [medium] Mutation check. Rejected: duplicate of backend#1.
  2. [low] Pin the 30 s sleep as `BASE_SLEEP_SECONDS` with a compile-time
     assert above the timeout. Accepted.
  3. [low] The step is `baseline` with detail `on demand …`; parse lines
     with `serde_json`. Accepted, merged with tui#1.
  4. [low] The diagnostic has no test; fine. No change.
- **tui**, approve-with-changes (23k tokens, 22 s).
  1. [medium] Print step times as `+<seconds>` offsets, `at` from the
     wrapper. Accepted, merged with lang:rust#3.
  2. [low] The Goal promised work spent; say step start times stand in for
     it. Accepted.
- **unix**, approve (26k tokens, 29 s).
  1. [low] Measure at 0.9 s/call. Rejected: duplicate of backend#2.
  Checked: a timeout kills the check's process group (`taskkill /T /F` on
  Windows), so the 30 s sleep ends at the 20 s timeout.

## Round 2 (body 56c58bd206a9)

- **backend**, approve (30k tokens, 21 s): all resolved; no new finding.
- **lang:rust**, approve (29k tokens, 10 s): all resolved; `chrono` is
  already a dependency for the RFC 3339 parse.
- **tui**, approve (25k tokens, 8 s): all resolved; check whether `at`
  carries fractional seconds when the message is first seen.
- **unix**, approve (27k tokens, 7 s): resolved; expect ~21 s on Windows.

codex: not run (ticket session).
