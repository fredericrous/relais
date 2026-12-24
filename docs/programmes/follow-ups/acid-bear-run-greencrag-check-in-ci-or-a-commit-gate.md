+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Run greencrag check in CI or a commit gate

Filed by the fold of fleet-orchestrator's sylvan-wheel (PR #1343), from that session's leftovers.

## Question

No CI workflow and no commit or push gate runs `greencrag check`, so a
module listed in two features (`crates/relais/src/cli/outcome.rs`, fixed in
PR #1343) reached main unnoticed. Make the feature-mapping check run on
every change: as a CI job, or as a greengate/amont gate, whichever this
repository's gates already favour.

## Look at

- `.github/workflows/` and the repository's greengate/amont gate config.
- How `greencrag check` reports errors versus warnings (warnings must not
  fail the gate).

## Answer looks like

A pull request whose `features/` mapping has an error is refused by CI or
by a gate, and `greencrag check` passes on main.

## Resolution
