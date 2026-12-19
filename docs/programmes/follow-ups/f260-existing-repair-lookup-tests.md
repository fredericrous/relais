+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Test the main-red guard's lookup of an existing repair ticket or PR

## Question

Filed from the main-red guard implementation. The guard's unit tests use a
fake `MainCi`. The production `existing_repair`, which searches the
follow-ups tickets on `origin/<default>` and the open PRs for one that names
a red job and the since sha, has no test. A miss files a duplicate repair
ticket. A false hit files none. Does the production lookup find a matching
ticket and a matching PR, and ignore closed tickets and unrelated text?

## Look at

- `crates/relais/src/cli/programme/drive/main_red.rs`: `GhMainCi` and its
  `existing_repair`.
- `crates/relais/tests/programme_next_id.rs`: a temp repository with a bare
  origin and a fake `gh` on `PATH`, the same harness this test needs.

## Answer looks like

Integration tests on a temp repository with a fake `gh`. A ticket on origin
naming the job and the sha9 is found. A closed ticket is not. An open PR
whose body names them is found as `#<n>`. Text naming only the job, or only
the sha, is not a match.
