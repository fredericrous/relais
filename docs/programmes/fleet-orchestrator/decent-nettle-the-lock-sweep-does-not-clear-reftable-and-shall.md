+++
type = "task"
mode = "afk"
status = "open"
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
