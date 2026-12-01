# Full reviews: relais launches a ticket session

All seats ran on sonnet, launched by the t05 ticket agent (no plan mode). Codex not run.

## Round 1 (body c47956951453)

- architect: approve-with-changes (18.5k, 20 s). 1 high stdout pipe dies with the launcher: accepted (file + own process group). 2 high blanket `CLAUDE_CODE_*` strip drops auth: accepted. 3 medium skill heading coupling: accepted (constant + test). 4 medium `RELAIS_LAUNCHER` gate: rejected (a second variable adds nothing). 5 low crash between handover and spawn: accepted.
- po: approve-with-changes (17.5k, 24 s). 1 high survive-the-driver unverified: accepted. 2 high claim end unverified: accepted (tombstone check). 3 medium no timeout/measure: accepted. 4 low flags without users: rejected (each has a user).
- lang:rust: approve-with-changes (26.2k, 27 s). 1 high check/steal race: accepted. 2 high env strip: accepted. 3 medium 8 h claim: accepted (stated). 4 medium `is_error`/`session_id`: accepted. 5 medium UUID bits: accepted. 6 low unbounded capture: accepted.
- unix: approve-with-changes (18.5k, 29 s). 1 high signals: rejected (Destination wants the session to outlive the driver). 2 medium env: accepted. 3 medium EPIPE: accepted. 4 medium exit codes: accepted. 5 low seam documented: accepted.
- tui: approve-with-changes (18.5k, 31 s). 1 high heartbeat: accepted at 5 min, no `--quiet`. 2 high no-report output: accepted. 3 medium escape sequences: accepted. 4 medium exit 3 output: accepted. 5 medium interrupt: rejected (as unix 1). 6 low output checks: accepted in part.
- backend: approve-with-changes (22.5k, 39 s). 1 high TOCTOU: accepted via rust 1. 2 high env: accepted. 3 medium child dead before SessionEnd: accepted (release leftover claim). 4 medium signals: rejected (as unix 1). 5 medium verification gaps: accepted. 6 low merge phases: accepted.

## Round 2 (body 7b2b73cc5dab)

- architect: approve (23.6k, 12 s). New: low launch file mode/retention (carried); low released claim on exit 4 looks free (rejected: the `prog/` branch holds the ticket anyway).
- backend: approve-with-changes (26.2k, 14 s). Not resolved: lock-held and race tests; new medium take-back test, low retention. Carried into implementation.
- lang:rust: approve (34.8k, 15 s). New lows: prefix rules tested, heartbeat via poll loop with injected interval, 0600/0700. Carried.
- po: approve-with-changes (22.7k, 14 s). New medium: the leftover-claim release hides SessionEnd failures, so print `released leftover claim` and measure it; low: exit 4 `next:` names the branch check. Carried.
- tui: approve-with-changes (25k, 15 s). New lows: result path on the launching line (carried); a signal message (rejected: no signal handling dependency, and the launching line names the session and file).
- unix: approve-with-changes (25.7k, 14 s). New lows: strip the exit-4 stderr lines; 0700/0600. Carried.

## Carried into implementation

1. `launches/` directory 0700, file 0600; cleanup is t11's (architect, rust, unix, backend).
2. Tests: held lock exits 1 with nothing launched; the take-back decision unit-tested (backend).
3. Identity variables dropped by exact name plus `CLAUDE_CODE_CHILD_` and `CLAUDE_CODE_MESSAGING_` prefixes, with a test that `CLAUDE_CODE_USE_BEDROCK` is kept (rust).
4. Heartbeat through a `try_wait` poll loop with the interval injectable (rust).
5. `relais: released leftover claim <U>` on stderr when the launcher frees one (po).
6. Exit-4 `next:` lines also say to check `prog/<slug>/<id>` and its PR (po).
7. The launching line names the result file (tui).
8. Exit-4 `result` lines stripped and cut like the report (unix).
9. Confirm what refreshes a work claim before the CHANGELOG states it (rust).
