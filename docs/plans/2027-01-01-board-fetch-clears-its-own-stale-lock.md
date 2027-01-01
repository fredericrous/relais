---
status: done
branch: prog/fleet-orchestrator/spicy-jar-the-board-fetch-can-still-be-sigkilled-past-its
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/spicy-jar-the-board-fetch-can-still-be-sigkilled-past-its
---
# The board fetch clears the ref locks a killed fetch left

## Goal

`stranded`'s board fetch (`git fetch origin --prune`) is ended by SIGKILL on
three paths: git outlasting the 1 s grace, a second signal during it, and the
2-minute wall. Git removes its lock files only on SIGTERM and SIGINT, so each
path can leave `refs/remotes/origin/<branch>.lock`, which the next fetch trips
on ("cannot lock ref"). After this change no path leaves a lock.

## Picture

```
board fetch ends without git's own cleanup (grace out | 2nd signal | wall)
  today: <ref>.lock stays ──▶ next fetch fails
  after: the group is dead ──▶ pass removes locks newer than the fetch's start
         (refs/remotes/origin, refs/tags, packed-refs.lock) ──▶ next fetch works
```

## Steps

1. `crates/greenlift/src/cli/programme/stranded/repository.rs`: `board` calls
   `fetch_board`, which notes the start time, runs `output`, and when the
   command ended without an exit (interrupted, timed out, killed) removes the
   `*.lock` files under `<git dir>/refs/remotes/origin`, `refs/tags` and
   `packed-refs.lock` modified since the start. The process group is already
   dead then, so the locks are not a running git's. A lock a concurrent git in
   the same checkout took after the start could be removed too (a risk the
   review named: that git's rename could publish an unfinished file). A
   git that could not be spawned is swept too (any lock removed then is
   another process's; filed as a follow-up to tell it apart, with the typed
   `CommandEnd` zen-canyon adds). The
   sweep also runs for a git that exited non-zero with a signal pending; it
   removes nothing of git's own then. It starts 2 s before the fetch (file
   times trail the clock), resolves the git directory first, also clears `packed-refs.new`, does not follow
   symlinks and says every lock it could not remove. The search and the removal each
   get 5 s (`SWEEP_WALL`), so no new filesystem call starts after 10 s (one that blocks is not cut
   short); the limits are untested, and what stays after them is said.
2. `crates/greenlift/src/cli/programme/stranded/repository/tests.rs`: a unit
   test for the wall: a fake `git` takes a ref lock and ignores SIGTERM; with a
   3 s wall `fetch_board` times out and the lock is gone.
3. `crates/greenlift/tests/programme_stranded.rs`: two tests with a `git`
   wrapper in the stub `PATH` that, for `fetch`, takes the ref lock and ignores
   SIGTERM: (a) one SIGINT, git outlasts the grace; (b) two SIGINTs, the
   second in the grace. Each asserts exit 130, the hung processes gone, no
   `*.lock`, and a plain fetch exits 0.
4. `features/stop-a-running-command.md` and
   `changes/board-fetch-clears-stale-lock.md`: say the board fetch's locks are
   cleared when it was killed.

## Phases
- [x] Phase 1: steps 1 to 4.

## Verification

- The signal tests run the real `greenlift programme stranded` binary against a
  stub `git` (the real fetch's lock is taken by the stub only); a real git
  killed mid-fetch was reproduced in keen-silo's finding.
- Results (2027-01-01): with the sweep stubbed out the three tests fail
  (lock left), the wall test included; with it all pass, the wall unit test too; `programme_stranded`
  25 tests and the stranded unit tests pass.
- The three tests fail without the sweep and pass with it.
- `cargo clippy -p greenlift --all-targets -- -D warnings` and `cargo fmt --all --check` exit 0; `cargo test -p greenlift --test it` (the feature map) passes. The rest of `cargo test -p greenlift` is left to CI.

## Code review
- relais: backend, lang:rust, unix
