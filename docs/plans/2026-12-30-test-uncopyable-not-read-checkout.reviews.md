# Full reviews: test an uncopyable not-read checkout

Round 1 (sonnet):

- backend: approve-with-changes (47k, 44 s). 1 [medium] a checkout that itself
  timed out with an uncopyable path is untested too: rejected as a disclosure,
  covered by lang:rust 2. 2 [medium] ask for "1 passed" and break the escaping
  too: accepted.
- lang:rust: approve-with-changes (36k, 52 s). 1 [medium] clippy needs
  `--all-targets`: accepted. 2 [medium] cover the timed-out case: accepted.
- tui: approve (23k, 13 s). unix: approve (23k, 14 s).

Round 2 (sonnet): backend (34k), lang:rust (34k), tui (20k), unix (18k): approve.

Codex: approve-with-changes. 1 [low] count every git, not one argument prefix:
carried into implementation (`gate.spawned(&[])`).
