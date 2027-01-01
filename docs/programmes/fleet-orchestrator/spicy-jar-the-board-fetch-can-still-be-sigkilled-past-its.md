+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the board fetch can still be SIGKILLed past its grace and leave a ref lock

## Question


Filed from the answer of [keen-silo](keen-silo-programme-load-and-stranded-git-calls-sigkilled.md) (greenlift PR #1858, merged as e4ba9769b5). The board fetch now stops with SIGTERM and a kill 1 s later, but three paths still SIGKILL it and can leave a ref lock: git outlasting the 1 s grace, a second signal during that second, and the fetch's 2-minute limit. They are the Non-goals of `docs/plans/2026-12-31-stranded-fetch-stops-gracefully.md`.

## Look at

- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`, `fn output`, and the plan's Non-goals.

## Answer looks like

Either each path is shown to leave no lock that the next fetch trips on, or the change removes the stale lock (for example, clearing a lock the killed fetch left) with a test for each path.

## Resolution

gist: the board fetch removes the ref locks a killed fetch left, with a test for each of the three SIGKILL paths.

Each path does leave a lock (shown by the tests failing without the change): a stub `git` that takes the ref lock and ignores SIGTERM stands for git outlasting the grace; two SIGINTs cover the second signal; a 3 s wall covers the wall. `fetch_board` in `stranded/repository.rs` now, when the fetch ended without an exit and its group is dead, removes the `*.lock` files modified since 2 s before its start under `refs/remotes/origin`, `refs/tags`, and `packed-refs.lock` and `packed-refs.new`. Plan: `docs/plans/2027-01-01-board-fetch-clears-its-own-stale-lock.md`.
