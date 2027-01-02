+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the stranded doc comment says SIGTERM always removes ref locks

## Question

The doc comment on `output` in `stranded/repository.rs` says SIGTERM makes `git fetch` remove the ref locks it holds. That is not always true: a signal during the ref writes can leave a 0-byte lock (see curly-yarn). Correct the claim wherever it appears.

## Look at

- `crates/greenlift/src/stranded/repository.rs`: the doc comment on `output`.
- `changes/stranded-fetch-stops-gracefully.md` and `features/stop-a-running-command.md`, which may state the same claim.

## Answer looks like

Each of the three places says what git removes on SIGTERM and SIGINT, and names the ref-write window where a lock can stay, or the claim is gone. A grep for "remove the ref locks" and "lock files on SIGTERM" finds no uncorrected line. The change is a doc fix only, and `relais programme check` exits 0.

## Resolution

gist: every corrected sentence now names the ref-write window where a 0-byte lock can stay after SIGTERM or SIGINT

The sentences that say git removes its lock files on SIGTERM or SIGINT now add that either signal
during the ref writes can leave a 0-byte lock: the doc comments in `stranded/repository.rs`,
`procs.rs`, `procs/session_kill.rs`, `fetch_locks.rs`, `reap/fetch.rs` and `load/fetch.rs`,
`docs/SPEC.md`, `features/stop-a-running-command.md` and two changelog fragments. No code changed.
The one other hit of "remove the ref locks", `changes/reap-fetch-clears-stale-lock.md`, is about
greenlift removing them and was left. `curly-yarn` had not landed. The dated records in `map.md`
(the keen-silo fold line) and in keen-silo's Resolution still state the claim without the exception.

relais run `run-6640ce1a8d17d-5e2a`, which wrote the edits, ended `budget_exhausted` in
`pre-commit-cargo-test`; they were checked by hand instead, with no successor run.
