---
status: approved
branch: prog/fleet-orchestrator/t36-rearm-given-up-events
repos: [relais]
ticket: relais:fleet-orchestrator/t36-rearm-given-up-events
plan-id: p-01M9KEFWSFKTJA9Z37P6F3F4R7
---
# Re-arm given-up drive events; an outage spends no attempts

## Review panel

👉 **Decide:** none — approve if one PR for the command and the no-spend drive change is right.
📍 relais · 1 phase · 1 PR · next: Phase 1 (code written; verify, review, push). Panel: backend, rust, unix, tui, architect, po (sonnet).
**Changed by review:** outage runs skip the daily cap and are bounded at 24; exact-slug, exit codes and stdout/stderr of `rearm`; Verification section.
**Verdicts:** round 1 six approve-with-changes; round 2 six approve-with-changes, backend re-run on the final body; mediums carried (RFC 3339 example text, page wording, `--json` shape).

## Goal

On 2026-12-11 (16:49 to 19:00) every model run the drive started failed with
`ECONNREFUSED` (macOS Local Network privacy), and the drive gave up 41 events
(`failed_said`, `attempts: 3`) that nothing starts again. Two parts:

1. `relais programme rearm <slug>|--all [--from T] [--to T] [--ticket id] [--dry-run] [--json]`
   puts each given-up entry of a programme's `events.json` back to `pending`
   with `attempts = 0`, `failed_said = false`, `network_retries = 0`, under the programme's drive
   lock. The slug must name exactly one programme with drive state: none or
   several is a usage error (exit 2) that names `rearm --all --dry-run`.
   A busy lock is skipped and the others are still done (exit 1, and the busy
   programme is listed in `--json`); an I/O error on one programme is reported
   and the rest continue (exit 1). stdout carries one line per event; the
   summary ends with the next step and goes to stderr. The next pass reads the
   entry's last session as a failed run and retries it. `--from`/`--to`
   (RFC 3339, `--to` exclusive) bound the last run's start.
2. A run whose result is an error naming `ECONNREFUSED`, `ENOTFOUND`,
   `EAI_AGAIN`, `ENETUNREACH`, `EHOSTUNREACH` or "Connection refused" is not an
   attempt: `start_run` keeps the count on the retry, and the failed run is kept
   in `earlier` marked `network`, which `runs_in_day` skips, so an outage does
   not spend the 20-runs-a-day cap either. The match reads only the result's error string (`is_error` true), never model text, and is knowingly textual, so
   each event has 24 such free runs (about four hours at the backoff) until
   `rearm` resets them; every later one counts as an attempt. A retry waits 600 s; the first held event of a
   UTC day is written once to the pass log and to `orchestrator/events.jsonl`
   as `network_down`, which the notifier pages once a day per programme.

## Phases

1. In `crates/relais/src/programme/launch.rs`, `crates/relais/src/programme/drive.rs`, `crates/relais/src/programme/notify.rs`, `crates/relais/src/cli/programme/drive.rs`, `crates/relais/src/cli/programme/watch/roots.rs`, `crates/relais/src/cli/programme/rearm.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs` and `crates/relais/tests/programme_drive.rs`:
   `network_down`, `rearm`, `RearmFilter`, the `rearm` command, the backoff,
   the free-run ceiling and the `network_down` page.

## Verification

- A given-up event is re-armed by `rearm`, then the next pass starts a run
  with `attempts = 1` (a non-network last result) or `attempts = 0` (a
  dead-network last result, a free run); a window or ticket that misses it, and `--dry-run`,
  leave `events.json` unchanged; an unknown slug exits 2.
- A dead-network run keeps `attempts`, is marked `network`, waits, and pages
  once per UTC day however many passes see it.
- Integration tests in `tests/programme_drive.rs` for the rearm flow and the
  24-run ceiling (the 25th counts as an attempt and is not marked `network`).
- The `network` marker and `network_retries` default when absent, so an older
  binary still reads `events.json`.
- Unit tests: `runs_in_day` skips `network` runs; `rearm` filters; `network_down`
  per needle and false when `is_error` is false.

After release (an operation, not a code phase): run `relais programme rearm
--all --dry-run`, then `relais programme rearm --all` once on this Mac and file
in the ticket's Resolution the events re-armed per programme and, after the next
pass, how many reached done. Target: at least 80% reach done after two
passes; an event that gives up again at attempts 3 is looked at for a cause other
than the network before any further `--all`.

## Code review
- relais: backend, lang:rust, unix (tui left out: no screen change; architect left out: no new module boundary or cross-repo contract)
<!-- panel: repos=relais -->
