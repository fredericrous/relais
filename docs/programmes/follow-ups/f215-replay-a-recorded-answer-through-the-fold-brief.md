+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Replay a recorded answer through the `Done` fold brief

## Question

The leftovers rule (PR #1113, plan `2026-12-16-drive-leaves-nothing-for-person`)
names a live check: "replay the t65 answer through the `Done` fold brief".
No relais command does that. `relais programme drive --dry-run` only reports
what the next pass would run (on 2026-12-16 it named a `done` fold of another
session, not t65), and `mcp__relais__replay` replays a task run, not a fold.
So the check could only be done by hand, once, and cannot be repeated when the
brief changes or the tick's model changes.

Should there be a read-only command that takes a recorded `DONE` or `HELD`
answer (a run directory under `drive/*/runs/`, or a result file) and the map it
belongs to, builds the `Done` fold brief exactly as the drive would, and prints
the brief and, with a flag, the model's fold output (its filed tickets, its
`left:` line), writing nothing to the map, `events.jsonl` or any repository?

## Look at

- `crates/relais/src/cli/programme/drive.rs` (`Said`, the `Done` brief,
  `parse_left`) and the behavioral replay fixtures from #1113.
- `drive --dry-run`'s output path, which already builds a plan without writing.
- homelab t65 (`docs/programmes/follow-ups/t65-cluster-vars-narrow-copies.md`),
  whose answer left a list for the person and is the live check's input.

## Answer looks like

A Resolution with the command's shape and a decision on whether it runs the
model or only prints the brief. A test where a recorded answer with a leftover
before the 6,000-character cutoff yields a brief that names the full source
and the leftovers rule. A first run on the t65 answer, its `left:` line and
the ticket ids it would file recorded in the Resolution; the leftovers rule's
live check closed with that run.

## Resolution

gist: `relais programme replay <slug> --result <file> [--ticket id] [--dir d] [--json]` prints the `Done` fold brief of a recorded answer, built by the drive's own `drive::brief`, and writes nothing.

- Shape: input is a ticket session's result file (`~/.local/state/relais/launches/<session>.json`); the ticket comes from `--ticket` or the `<session>.launch.json` beside it; the map is read like `reap` does. `--json` adds `truncated` and the answer's own recorded `left:`.
- Decision: it prints the brief and never runs a model. The brief tells the fold to open and merge a PR, so a model run of it cannot be write-free. A person who wants the fold's output hands the printed brief to a model under plan mode.
- Test: `a_leftover_before_the_cutoff_gets_the_full_source_and_the_leftovers_rule` (an answer past 6,000 characters with a leftover before the cutoff gets a brief naming the result file and the leftovers rule), plus unit tests for the refusals and the launch-record lookup. No test runs the command end to end; its read-only claim rests on reading it.
- First run, homelab t65 (`da7a1a25-5ba2-44f0-90ec-980677f675cf`): the brief builds (5,330 characters, not truncated, its leftovers rule and `left:` grammar present, the carried review findings and the three person steps inside the embedded answer). The recorded answer predates the rule and has no `left:` line. The ticket ids a fold would file are the model's output, so none are recorded: the live check ran as far as the brief, and stopped at the decision above.
- Carried, not fixed: the brief is built beside the drive's assembly, not through a shared helper (a drive change is not caught here); the leftovers plan's live-check line is left as written; the feature map has no `programme replay` scenario.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f215-replay-a-recorded-answer-through-the-fold-brief.md
