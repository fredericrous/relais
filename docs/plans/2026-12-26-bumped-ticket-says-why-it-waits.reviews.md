# Full reviews: a bumped ticket says why it waits

## Round 1 (sonnet)

- backend, approve-with-changes (59k, 56 s): (1) high, the disk-floor leave must not use `queued_bumps`, which would drop every bump: accepted. (2) high, the reason list was incomplete: accepted. (3) high, no sent marker and a clock that never resets: accepted. (4) medium, an unwritable directory repeated the event: accepted.
- lang:rust, approve-with-changes (70k, 64 s): (1) high, missing `capacity_unread` (accepted) and `host_reserved` (left out: `Room::admits` never makes a bumped ticket yield). (2) high, one judging function that every exit reaches: accepted. (3) high, an unbroken streak: accepted. (4) medium, typed reasons: accepted. (5) medium, temporary file first: accepted.
- tui, approve-with-changes (39k, 45 s): (1) texts that fit with commands whole; (2) the page says its command only lists; (3) `<repo>`; (4) help: accepted.
- unix, approve-with-changes (45k, 47 s): (1) high, "once" under a lasting write failure, and the page's identity: accepted. (2) medium, repeat the ticket on the `waits:` line: rejected, ids run to 90 characters and the row to 80 columns; the help sends scripts to `--json`.

## Round 2 (sonnet)

- backend, approve-with-changes (43k, 45 s): (1) high, only an observed end of the refusal breaks the streak: accepted.
- lang:rust, approve-with-changes (56k, 56 s). tui, approve (19k, 20 s). unix, approve-with-changes (19k, 20 s).
- backend on the final body, approve-with-changes (19k, 14 s): low only.

## Codex (codex-cli 0.169.0, high effort)

- approve-with-changes: (1) high, keep the budget observation apart from the reason: accepted, shortened. (2) medium, account for the incident's four in-flight records: done, in the ticket's Resolution.

## Carried into implementation

1. The full-host test cases give the budget room (backend, medium).
2. `close_line` hands the pass its budget, `over` and host reason; the walk sets no `mac_over` on a full Mac (backend, medium).
3. Under the disk floor, `Bumps::list` filtered to the map, since `for_map` returns no arrival (backend, low).
4. A previous judgement over 1 hour old ends the streak (lang:rust, medium; backend, low).
5. `disk_low` reads `disk low; see what reap frees: relais programme reap --all --dry-run` (tui, low).
6. A failed append removes the temporary file and skips the rename, so the next pass retries (unix, low).
