# Full reviews: host slot record names the check

## Round 1 (all sonnet, all approve-with-changes)

- backend (64k tokens, 69 s): the holdout call site had no check (high); a blank name (low); a cut by bytes (low). All accepted.
- lang:rust (42k, 56 s): the holdout call site (high); cut by char (low). Accepted.
- tui (32k, 27 s): cap 40, not 60 (medium); drive a stamp command at 80 columns (medium). Accepted.
- unix (43k, 56 s): the whole argv in clear text could hold a secret (high); control and bidirectional characters (medium). Accepted.

## Round 2 (all sonnet, all approve-with-changes; every round 1 finding resolved)

- backend (26k, 26 s), tui (14k, 11 s): the driven row reads `sleep 30`, not `sleep` (low). Carried into implementation.
- unix (14k, 12 s): the two-word limit counts the program; `tool login hunter2` gives `tool login` (medium). Carried into implementation.
- lang:rust (32k, 39 s): write out the invisible ranges (low). Rejected: `greenharness_slots::is_invisible_format` is public and already a dependency.

## Codex

Not run: usage limit until 2026-12-26, tried twice.
