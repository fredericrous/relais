---
status: done
branch: prog/follow-ups/f215-replay-a-recorded-answer-through-the-fold-brief
repos: [relais]
adrs: []
ticket: relais:follow-ups/f215-replay-a-recorded-answer-through-the-fold-brief
---
# Replay a recorded answer through the `Done` fold brief

## Goal
Add `relais programme replay <slug> --result <file>`: it builds the `Done`
fold brief from a recorded ticket-session answer exactly as the drive does
(`drive::brief`, same `Said`, same cutoff) and prints it. It writes nothing
to the map, `events.jsonl`, `events.json` or any repository.

## Decision
- Default: print the brief only. No model runs.
- No `--ask`: the real brief tells the model to merge a PR, so a model run of it
  cannot be write-free. The brief is printed; a person may hand it to a model
  under plan mode by hand.
- Input: a result file (Claude `-p` JSON with `result`); the ticket comes
  from `--ticket` or the `<session>.launch.json` beside the file. A result
  that is an error, another session's, a `HELD` or has no `DONE` line is
  refused (the drive builds no `Done` event from it), and the ticket must be
  on the map.

## Steps
1. `cli/programme/replay.rs`: `ReplayArgs`, `replay_command`, a pure
   `replay_brief` over `drive::brief`; wire `Replay` in `cli/mod.rs`.
2. Tests: an answer past the cutoff yields a brief naming the full result file
   and the leftovers rule; the refusals (`done_answer`) and the launch-record
   lookup (`ticket_beside`) are unit tests. That the command has no write path
   was checked by reading it (it calls `resolve_dir` with `LastFetch`, reads
   two files and prints); no test runs `replay_command`.
3. First run on homelab t65's answer, recorded in the ticket's Resolution. The
   fold's own `left:` and filed ids need a model run, which this command
   does not make, so the live check stops at the brief.

## Code review
architect

## Carried review findings
- The brief's `Event`, ticket path and `Said` are built beside the drive's, not
  shared: a later change to the drive's assembly is not caught here. A shared
  `done_brief` helper in greenlift-programme would fix it.
- `recorded_left` reads a `left:` line a ticket session is never asked for; it
  is mostly `null`.
- `features/work-programme-tickets.md` has no `programme replay` scenario yet.
