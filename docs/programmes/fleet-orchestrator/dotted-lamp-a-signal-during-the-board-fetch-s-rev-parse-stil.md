+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a signal during the board fetch's rev-parse still starts the fetch

## Question


A signal that cancels the board fetch's `git rev-parse` does not stop the fetch from starting, so the sweep cannot run afterwards. It should return interrupted before the fetch starts. Source: leftover of spicy-jar (greenlift PR #1887).

## Look at
- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`: the `rev-parse` call before `fetch_board`'s fetch.

## Answer looks like
A signal during `rev-parse` returns interrupted with no fetch process started; a test with a signalled stub `rev-parse` asserts that no fetch ran.

## Handoff
2027-01-01. Held on `run-66406df333541-139e` (`budget_exhausted`): its check
`pre-commit-cargo-test` was still queued for a host slot when the run's wall
time ended. The run's candidate is committed on this branch. By hand,
`cargo test -p greenlift --test programme_stranded` gave 29 passed with the
fix on main at `ebc01d5782`; with `repository.rs` from before the fix, both
new tests failed on `could not look for ref locks` (run before the rebase).
Left: this ticket's Resolution, the pull request and the merge, on the plan
`docs/plans/2027-01-01-signal-during-fetch-rev-parse.md`.
