# Full reviews: give each test process its own pgrep probe pattern

Every seat ran on sonnet. Round 1: body d7eab9cf564f. Round 2: body 59d1371a5b73.

## Round 1

- **backend**, approve-with-changes (25k, 34 s): [high] the new test's own
  query can overlap another thread's probe under `cargo test`; [medium] the
  decoy's pid can be real; [low] "none skipped" cannot be observed. Accepted.
- **lang:rust**, approve-with-changes (26k, 28 s): [high] the same race;
  [medium] say how the decoy is held, `sh` may `exec` its last command;
  [medium] one shared `probe_pattern(pid)`. Accepted.
- **tui**, approve-with-changes (16k, 22 s): [low] "no working pgrep" is the
  wrong cause when something matched; [low] the decoy's pid. Accepted.
- **unix**, approve-with-changes (19k, 30 s): [high] the same race; [low] the
  decoy's pid; [low] kill and wait the decoy, EOF only a backstop. Accepted.

## Round 2

- **backend**, approve-with-changes (20k, 33 s): all resolved. [low] name the
  check for a leftover decoy, `pgrep -f '9f8e7[d]'` exits 1. Carried.
- **lang:rust**, approve-with-changes (27k, 19 s): all resolved. [low] the
  decoy's pid needs a `u64`. Carried.
- **tui**, approve (15k, 16 s): all resolved.
- **unix**, approve (15k, 13 s): all resolved.

Codex did not run: usage limit until 2026-12-26.
