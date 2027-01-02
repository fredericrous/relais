+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the lock sweep does not clear reftable and shallow.lock locks

## Question


The board-fetch lock sweep does not clear reftable locks or `shallow.lock`. Source: leftover of spicy-jar (greenlift PR #1887).

## Look at
- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`: the list of lock files the sweep clears.
- The git version on the hosts, and whether a killed fetch leaves either lock file there.

## Answer looks like
Either the sweep clears reftable and `shallow.lock` files modified since the fetch started, with a test for each, or the Resolution records with evidence that a killed fetch never leaves them on the hosts.

## Resolution

gist: the board fetch's lock sweep now clears `reftable/*.lock` and `shallow.lock`.

A killed fetch does leave both. Measured on 2027-01-01 with git 2.56.1: a fetch
holding `shallow.lock` or `reftable/tables.list.lock` removes it on SIGTERM and
leaves it on SIGKILL. `stranded`'s board fetch now removes those modified since
2 s before it started, with a test for each; real `git fetch` runs succeeded
after the sweep in both repository kinds. The shared sweep of `reap`'s fetch and
`stranded`'s base fetch (`fetch_locks::clear`) does not clear either yet.

Plan: `docs/plans/2027-01-01-board-fetch-sweeps-reftable-shallow-locks.md`.
