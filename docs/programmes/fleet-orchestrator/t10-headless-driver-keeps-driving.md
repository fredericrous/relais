+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A headless driver keeps driving past its first turn

## Question

drive-only t22 found that a resumed driver is a headless `claude -p` that
ends at the end of its turn, so it drives only while that turn lasts. A
driver the orchestrator starts would be headless too. Does a `claude -p`
turn wait for its background `relais programme launch` calls, and what
ends it? How does a headless driver go on after a launch reports, and how
does it clear at its 200k bound with no clear-relay?

## Look at

- drive-only t22's Resolution ("Fog made precise") and t05's launcher.
- `claude --help` for `-p`, `--resume` and background tasks; one short
  measured run with a stub programme, as t22's live proof did.

## Answer looks like

Measured: what ends a headless driver's turn. Then the way it keeps
driving (the orchestrator re-resumes it at each report, a loop inside the
turn, or something else) and how it clears, with a task ticket for the
change.

## Resolution

Relais inspect run `run-661f0cd41267f-111fe`, 2026-12-06: read the launcher
and `claude --help`, and ran three `claude -p --model haiku` probes in
`/tmp/t10-probe` (outside the repository).

gist: a `claude -p` process waits for its background tasks and starts a new turn on each completion, so a headless driver keeps driving inside one process; it clears by ending with nothing in flight and a reader starting a fresh `claude -p` from its drive line.

- **Measured, correcting t22:** the turn ends while a background task runs,
  but the process does not. The task's `task_notification` starts a new turn
  in the same process (run 2: turn 1 ended at 19 s, the 20 s task's
  notification started turn 2 at 37 s, exit at 40 s). A turn started that way
  can start another background task, and the process waits for it too (run
  3: three turns, exit at 25 s). The process exits at the first turn that
  ends with nothing in flight.
- **How it keeps driving:** one `launch` or `wait` background call per
  running ticket; each report re-enters the driver, which starts what became
  ready. A re-resume per report is rejected: it reloads and grows the
  transcript.
- **How it clears at 200k:** it counts its own context (no status line in
  `-p`), stops its waits with `TaskStop` (sessions are detached, so only the
  wait is lost), writes `no-resume/<uuid>` for itself so the watcher leaves
  it, and ends with the drive line. Its `--output-format json` `result`
  holds that line. Nothing reads it today: a reader that starts
  `claude -p "<drive line>" --session-id <new>` is the new piece.
- **Inferred, not measured:** `TaskStop` in `-p` ends a wait with no
  notification turn; no duration cap on a background task was found (a
  ticket wait lasts about 30 min); a background call killed under memory
  pressure arrives as an error notification.
- Odd but immaterial: the probe's assistant messages named sonnet while
  `modelUsage` named haiku.

Ticket: t18 (dropped 2026-12-06).

Superseded 2026-12-06 (re-chart): no driver session stays alive; the tick
drives and a model runs once per event, so the 200k relay is not built
(t18 dropped). The measurement still holds for any headless session. See
[t27](t27-tick-drives-programmes.md).
