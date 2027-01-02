+++
type = "task"
mode = "afk"
status = "closed"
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

gist: three of the four fetches already cleared the lock; the load fetch now does too, with SIGINT and SIGTERM tests.

- Board fetch (`stranded`, `stranded/repository.rs`): already covered by spicy-jar (PR #1887). Its
  sweep runs whenever the fetch ended without its own exit status, SIGTERM and SIGINT included, so
  it also removes the 0-byte lock a signal in the ref writes leaves.
- Step fetch and reap fetches (`reap/fetch.rs`): already covered by `bbd72a98bf` (fix(reap): clear
  the locks a killed fetch left), which sweeps on a cancel, the wall or a signal.
- Load fetch (`load/fetch.rs`, the fetch before a programme is read, unless `--no-fetch`): the
  one that left it, and the one this ticket changes. Plan `docs/plans/2027-01-02-load-fetch-clears-its-lock.md`:
  when its `git` ends by a signal, the ref locks modified since 2 s before it started are removed
  (`fetch_locks::clear`), the fetch runs with `--no-auto-maintenance`, and `fetch_all` says how many
  were removed and names each that may stay. Tests `a_git_sigint_ends_in_its_ref_writes_leaves_no_lock`
  and `a_git_sigterm_ends_in_its_ref_writes_leaves_no_lock` signal a real `git fetch` from a
  `reference-transaction` hook at `committed`, then the next fetch succeeds with no `*.lock` under
  `.git`; `a_git_that_exits_with_a_code_keeps_its_locks` holds that a coded exit removes nothing, and
  `a_sigint_during_the_up_front_fetch_ends_the_drive_and_names_the_lock_left` checks the drive's line.
- The sweep needs greenlift to outlive its `git` (a command that defers signals, its backstop, or
  `git` alone signalled). `list`, `check`, `waits` and the other views do not defer signals, so a
  Ctrl-C there ends greenlift with its `git` and nothing sweeps; the plan keeps that as a non-goal.
