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
