+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# reap and the forge reads' guarded fetches keep the SIGKILL paths

## Question


The guarded fetches in `reap` and in the forge reads have the same SIGKILL paths as the board fetch and can leave a ref lock. Source: leftover of spicy-jar (greenlift PR #1887), which named them as a follow-up.

## Look at
- greenlift `reap` and the forge-read fetch sites, and `features/stop-a-running-command.md`.
- The board fetch fix of PR #1887, for the pattern.

## Answer looks like
Each guarded fetch in `reap` and the forge reads either stops with SIGTERM before any SIGKILL and clears the locks it left, or a test shows that no lock is left on each path.

## Resolution

gist: reap's fetch, the lossless reap's and stranded's base fetch now clear the ref locks a SIGKILLed git fetch left, each path tested.

The guarded fetches were three: `reap`'s `git fetch origin`, the lossless reap's `git fetch --prune origin` and the fetch of the base `stranded` makes while it acts on a branch (`fetch_base`, beside the forge client). The forge client's own reads run `gh`, `curl`, `git config`, `git remote get-url` and `git ls-remote`, which take no ref lock. All three now go through `Runner::fetch`, whose real runners (`Real`, `RealProbes`, and `stranded`'s `LockFree` wrapper) call `reap/fetch.rs`'s `fetch_process`. It resolves the common git directory, holds the signal guard across the fetch and its sweep, and removes the ref locks modified since 2 s before the start (`fetch_locks.rs`, ported from the board fetch, a symlinked root refused) when the fetch ended as a cancel, at its wall or by a signal, or exited non-zero with a signal pending, and its group is dead. An own exit and a spawn failure remove nothing; a wait error or a refused group kill keeps the locks and says why. Tests (`reap/fetch/tests.rs`) cover the wall, the grace, a late signal, an early signal, an own exit, a spawn failure, the keep decision and a real `git fetch` killed at its wall through both real runners. Removing the sweep makes the wall, grace, late-signal and real-runner tests fail. Routing tests cover the three call sites. Plan: `docs/plans/2027-01-01-reap-and-stranded-fetches-clear-locks.md`.
