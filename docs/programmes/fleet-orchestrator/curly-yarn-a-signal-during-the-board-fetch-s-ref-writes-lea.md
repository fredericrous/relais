+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a signal during the board fetch's ref writes leaves a 0-byte ref lock

## Question

A Ctrl-C or SIGTERM during the board fetch's ref writes can leave an empty `.git/refs/remotes/origin/<branch>.lock`, and the next `git fetch` then fails with `cannot lock ref … File exists` until the file is removed. Clear the lock the stopped fetch left, with a test. Check the load fetch and the guarded step and reap fetches, which run the same `git fetch`, for the same leak.

## Look at

- The reproduction in the closed ticket zen-knoll-a-ctrl-c-of-a-slow-fetch-from-a-real-ssh-remote (greenlift PR #1888): plain `git fetch` from a local bare origin, signalled at its first lock, left one empty lock in 17 of 50 runs with SIGTERM and 20 of 50 with SIGINT, with no greenlift and no ssh.
- The board fetch, the load fetch and the guarded step and reap fetches in the greenlift crate, under `crates/greenlift`.
- The merged spicy-jar fix (greenlift PR #1887): it removes the ref locks a SIGKILLed fetch left. Check whether it covers a SIGTERM or SIGINT during the ref writes; this ticket stands only if it does not.

## Answer looks like

A test signals a `git fetch` during the ref writes with SIGINT and with SIGTERM, and the next fetch succeeds with no `*.lock` left under `.git`; or the run names the lock path when it cannot clear it. The answer says which of the four fetches the fix covers and whether spicy-jar already did.

## Resolution

