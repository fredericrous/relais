+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
due = "2027-01-08"
repos = ["relais"]
+++
# Measure the main-red guard's `gh` reads, limit them to one workflow if needed

## Question

Filed from the main-red guard plan. On each cache refresh (every 5 min a
repository), the guard reads the main runs list and the jobs of the two
newest runs of each workflow, and up to 10 more when a job is red. The plan
estimated about 13 calls a refresh, about 156 an hour for each repository,
against GitHub's 5000 an hour. Does the real rate stay well under the limit,
or should the read be limited to the CI workflow?

## Look at

- `crates/greenlift-programme/src/programme/main_ci.rs`: `read_verdict` and
  its per-run jobs cache under `<state>/orchestrator/main-ci/jobs/`.
- `gh api rate_limit`, read at an idle time and again while the tick drives
  several maps.
- Before-count: 0 (2026-12-19), the guard not yet released.

## Answer looks like

The measured calls an hour for each repository, and the rate-limit headroom.
If the guard uses more than 10% of the hourly limit, filter `actions/runs` to
the workflow that holds the test jobs (`workflow_id`), with a test. The agent
judges, on request.
