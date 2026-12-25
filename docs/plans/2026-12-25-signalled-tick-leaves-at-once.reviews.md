# Full reviews: a signalled tick leaves at once

All seats on sonnet. Codex: usage limit until 2026-12-26.

## Round 1

- backend: approve-with-changes (74k, 98 s). The hourly reap's probe was missed; a cut probe reads as a failure; the claim check observed nothing; the stale want; the fake git outlives the probe. All accepted.
- lang:rust: approve-with-changes (68k, 108 s). The claim check cannot fail; "a start failed" on a cut capacity probe; `probe` needs a default; untested rows; the fake git. All answered.
- tui: approve-with-changes (53k, 62 s). A Ctrl-C must not read `drive failed`; the capacity reason; the probe's name; the demand warning; the silent wait. All accepted.
- unix: approve-with-changes (58k, 76 s). The claim check; SIGINT ignored in a background run; the fake git: accepted. "Keep it a failure on purpose": rejected for tui's reading.

## Round 2

- unix: approve (32k, 25 s).
- backend: approve-with-changes (80k, 91 s), lang:rust: approve-with-changes (43k, 30 s), tui: approve-with-changes (41k, 32 s).

## Carried into implementation

- backend 1: `skipped: interrupted` is for a map cut while being prepared; a map cut in the walk is logged as a `pass`.
- backend 2: every `pass.log` line ends in `failed=N`, so the test looks for `failed:` and `drive failed`.
- backend 3: a cut reap waits for the next due time, already claimed.
- lang:rust 1: an end-to-end test signals the tick while the hourly reap's probe hangs.
- tui 1 (low), not taken: a stderr line while a signal waits for a claim. The wait is as today, and new output is beyond the ticket.
