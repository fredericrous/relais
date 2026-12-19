---
status: open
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
- `--ask`: run the fold model (`RELAIS_DRIVE_SMALL_MODEL`, or `--model`) once
  with `claude -p --permission-mode plan`, the brief followed by a replay
  notice (edit nothing, open no PR, answer with the `left:` line and the
  ticket ids it would file), and print its text answer. The real brief tells
  the model to merge a PR, so it is never run unguarded.
- Input: a result file (Claude `-p` JSON with `result`); the ticket comes
  from `--ticket` or the `<session>.launch.json` beside the file. Detail is
  the answer's `DONE`/`HELD` line.

## Steps
1. `cli/programme/replay.rs`: `ReplayArgs`, `replay_command`, a pure
   `replay_brief` over `drive::brief`; wire `Replay` in `cli/mod.rs`.
2. Tests: an answer with a leftover before the 6,000-character cutoff yields
   a brief that names the full result file and the leftovers rule; the
   command writes no file.
3. First run on homelab t65's answer; record `left:` and ticket ids in the
   ticket's Resolution, closing the leftovers rule's live check.

## Code review
architect
