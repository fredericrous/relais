+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# full cargo test overruns the 30 min check limit

## Question

Filed from the held report of fleet-orchestrator elfin-magpie (session
`35b0db94-20ab-4916-89ad-d5139008f00b`, 2026-12-27). Its leftover: relais's
full `cargo test` check cannot finish inside its 30-minute limit when the host
is loaded, so a good candidate ends `budget_exhausted`.

Evidence: `run-6639c6202f098-84d9` attempt 2 ran out of its work budget inside
the full `cargo test` with no failed test; `run-6639da69f6325-cfa1` (a `verify`
of the same candidate) hit the `pre-commit-cargo-test` command's
`timeout_seconds = 1800` (`relais.toml`) with no failed test. The suite was
measured at 367 s on 2026-10-25 and 837 s at load near 150 on 2026-10-29.

What should change so a loaded host does not turn a green candidate into
`budget_exhausted`: a higher or load-scaled timeout, a check that waits for the
load to drop before it starts (the host slot counts weight, not load), or a
retry that does not spend the work budget? murky-guava (closed) already ruled
out scoping the suite by crate.

## Look at

- `relais.toml` `[[verification.profiles.default.commands]]`
  `pre-commit-cargo-test` (`timeout_seconds`, `weight`).
- `~/.local/state/relais/runs/run-6639c6202f098-84d9/events.jsonl` and
  `run-6639da69f6325-cfa1`: the load average and the suite's progress at the
  stop.
- wooden-sled (closed) and f273 (closed): what the work budget counts.

## Answer looks like

A measured cause (load, slot wait, or the suite's own growth) and a change that
lets the next loaded-host run of the suite end on its tests' verdict, or a
recorded no-change with the numbers.
