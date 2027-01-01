+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution
gist: a signal before `stranded`'s board fetch now returns interrupted and starts no fetch

`fetch_board` checks for a pending deferred signal after `git rev-parse
--git-common-dir` and before it spawns the fetch. Two tests through the binary
(SIGINT, SIGTERM) hang a stub `rev-parse` and assert that no fetch ran; both
fail without the check. Run `run-66406df333541-139e` wrote the candidate and
ended `budget_exhausted` with its cargo test check still queued; the session
verified and landed it by hand. Plan:
`docs/plans/2027-01-01-signal-during-fetch-rev-parse.md`.
