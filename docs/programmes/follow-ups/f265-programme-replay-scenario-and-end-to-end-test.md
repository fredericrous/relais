+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Cover `programme replay` with a scenario and an end-to-end test

## Question

Filed from f215's final answer (PR #1208, merged 2026-12-19). Two gaps remain
on `relais programme replay`: `features/work-programme-tickets.md` has no
`programme replay` scenario, and no test runs `replay_command` end to end, so
its read-only claim (it writes nothing to the map, `events.jsonl` or any
repository) rests on reading it. Also, `--json`'s `recorded_left` is `null`
for every answer recorded before the leftovers rule. What scenario and test
pin the command's output and its writing nothing, and should `recorded_left`
stay in `--json` when it is mostly `null`?

## Look at

- `crates/relais/src/cli/programme/` (`replay_command`) and its unit tests.
- `features/work-programme-tickets.md` and how other programme commands appear there.
- f215's Resolution (Carried, not fixed).

## Answer looks like

A feature scenario for `programme replay`, an end-to-end test that runs the
command on a fixture and asserts the map and `events.jsonl` are unchanged, and
a decision on `recorded_left`.

## Resolution
