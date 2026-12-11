---
status: approved
branch: prog/fleet-orchestrator/t36-rearm-given-up-events
repos: [relais]
ticket: relais:fleet-orchestrator/t36-rearm-given-up-events
---
# Re-arm given-up drive events; an outage spends no attempts

## Goal

On 2026-12-11 (16:49 to 19:00) every model run the drive started failed with
`ECONNREFUSED` (macOS Local Network privacy), and the drive gave up 41 events
(`failed_said`, `attempts: 3`) that nothing starts again. Two parts:

1. `relais programme rearm <slug>|--all [--from T] [--to T] [--ticket id] [--dry-run] [--json]`
   puts each given-up entry of a programme's `events.json` back to `pending`
   with `attempts = 0`, `failed_said = false`, under the programme's drive
   lock (a busy lock is skipped, exit 1). The next pass reads the entry's last
   session as a failed run and retries it. It prints each event re-armed.
   `--from`/`--to` (RFC 3339) bound the last run's start.
2. A run whose result is an error naming `ECONNREFUSED` (or kin) is not an
   attempt: `start_run` keeps the count on the retry. A retry of such a run
   waits 600 s, so one dead network does not spend the 20-runs-a-day cap; the
   first held event of a UTC day is written once to the pass log and to
   `orchestrator/events.jsonl` as `network_down`, which the notifier pages once
   a day per programme.

## Phases

1. `programme::launch::network_down`, `programme::drive::{rearm, RearmFilter,
   run_network_down}`, the `rearm` CLI module, the drive's backoff and the
   `network_down` page. Tests in `tests/programme_drive.rs`: a given-up event
   is re-armed by the command and run again by the next pass; a run that hit a
   dead network keeps its attempt count, waits, and pages once.
2. Run `relais programme rearm --all` once on this Mac after release and file
   what came back in the ticket's Resolution.

## Code review

backend
