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

## Handoff

2027-01-01: held. The change is implemented and committed on this branch; no PR.
Relais run `run-66406dd718005-eeb9` ended `blocked (baseline_unrunnable)`: its
`cargo-test` check failed one timing test under load
(`programme_graph_tty::closing_the_terminal_ends_the_viewer_within_a_second`,
untouched by the change), and the same check on the base hit the 1800 s limit.
Passed by hand afterwards: fmt, clippy, the stranded unit tests (the two new
ones fail without the fix), `programme_stranded`, `it`, `programme_graph_tty`.

Left: the plan's real-git check, the implementation review, the PR and merge,
and the Resolution.
