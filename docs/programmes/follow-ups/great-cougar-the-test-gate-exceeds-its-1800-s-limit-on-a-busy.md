+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The test gate exceeds its 1800 s limit on a busy host

## Question

Filed from the held report of sparse-globe (session's run
`run-663901d4df937-3a5f`, 2026-12-26). The verification command
`amont run --stamp pre-commit-cargo-test` (label `amont@baaf62aa`) has a limit
of 1800 s in `relais.toml`. In that run it took:

| tree | duration | end |
| --- | --- | --- |
| candidate | 1790 s | exit 1, one flaky test (dainty-foal) |
| base `f5c39721` | 1800 s | wall limit |
| base, retry | 1800 s | wall limit |

The run then ended `blocked` (`baseline_unrunnable`) with a finished worker
paid for. The limit was set from 367 s measured on 2026-10-25 and raised on
2026-10-29. Has the suite grown, or was this only host load, and what stops a
busy host from blocking a run this way?

## Look at

- `relais.toml`, `[[verification.profiles.default.commands]]` for
  `pre-commit-cargo-test`, and the comment on its limit
- `~/.local/state/relais/runs/run-663901d4df937-3a5f/`: `events.jsonl` and
  `logs/` (`attempt1-cmd6.log`, `base-cmd6.log`, `base-cmd6-retry1.log`)
- murky-guava's Resolution: scoping the profile by crate saves 9 to 13%, so it
  is not the answer
- wooden-sled: a queue inside the gate may be counted as the command's time

## Answer looks like

- The suite's duration measured alone on the host and under agent load, and
  the split between building, testing and waiting in the run above.
- A change that follows from it: a new limit with its measurement in the
  comment, a shorter suite, or a limit that does not count waiting.
