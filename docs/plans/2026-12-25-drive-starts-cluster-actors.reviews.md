# Full reviews: The drive starts cluster actors

All seats ran on sonnet on 2026-12-25. Codex did not run: its usage limit holds until 2026-12-26.

## Round 1

- **backend** (approve-with-changes, 63k, 116 s). Accepted: `adds=contract`; exit 75 must not cover an actor that already exists; `actor` is also a local launcher; the fork PR could be lost when a pass dies after the merge; seats over-committed between passes; ADR-0024 contradicted. Rejected: dropping the kept claim, since the ticket and t55's D3 say a failed start never loses it.
- **lang:rust** (approve-with-changes, 65k, 102 s). Accepted: a cluster start uses none of the Mac's room; a `cluster` record field; the kept claim against the pass's release; a launcher that cannot be spawned; tests; Phase 4's files.
- **tui** (approve-with-changes, 57k, 46 s). Accepted: say a failed start, a waiting PR and unread seats; a next command for a held event; the `--cluster` retry and refusal.
- **unix** (approve-with-changes, 30k, 40 s). Accepted: the exit contract, the launcher's precedence, 75 only on a cluster record.

## Round 2

- **backend** (approve-with-changes, 55k, 106 s; approve on the final body, 28k, 21 s).
- **lang:rust** (approve-with-changes, 51k, 67 s). Accepted: `launch --cluster` exits 75 when the launcher cannot be spawned.
- **tui** (approve-with-changes, 23k, 21 s). **unix** (approve-with-changes, 33k, 32 s).
- **architect**, first read (approve-with-changes, 53k, 54 s). Accepted: ADR-0025 replaces two heads; the merge without a review on record is stated; the PR's fork is named in the settings; one repository per eligible ticket.
- **po**, first read (approve-with-changes, 23k, 28 s). Accepted: the live proof has no hand step; `cluster_start_failed` is journalled; the least recently asked PR goes first; the numbers that trigger a rollback.

## Carried into implementation

- The record's `cluster` field lands with the counts, in Phase 1 (backend, rust).
- A kept claim lasts its 8 h hold; past it the ticket is any ready one (backend).
- A cluster record is live while its claim is held and it has no report and no exit status (rust).
- Tests: a drive's Mac start does not pass `RELAIS_LAUNCHER`; 75 on another record is an ordinary end (rust).
- The ship command a held event names carries its checkout; a refused PR gets no ship command (tui).
- `cluster start failed` prints the full path of the `.err` file (tui).
- `launch.sh` exits 1, not 75, when its cleanup left something behind; its header lists 75 (unix).
- `RELAIS_LAUNCHER_RESUME` is removed with `RELAIS_LAUNCHER`, and a cluster launch reads neither (unix).
- PRs are asked by their latest ask, a never-asked one first (backend).
