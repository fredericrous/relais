---
status: done
branch: prog/fleet-orchestrator/limber-cork-the-board-fetch-lock-sweep-lacks-tests-for-tags
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/limber-cork-the-board-fetch-lock-sweep-lacks-tests-for-tags
plan-id: p-01MB9MAF9J5R2ZR1T980ACGJCD
---
# The board fetch's lock sweep cases are tested

## Review panel
👉 **Decide:** none — approve if a clock argument is an acceptable test seam.
📍 relais · 1 phase · 888 words · next: implement Phase 1. Panel: backend (sonnet-5-6).
📄 Full reviews: [2027-01-01-lock-sweep-cases-tested.reviews.md](2027-01-01-lock-sweep-cases-tested.reviews.md)
**Changed by review:** `GIT_DIR` isolation for tests that run `fetch_board`; non-lock files kept; T7.
**Verdicts:** 1 approve-with-changes; 2 carried; words 624 → 888 (×1.42).

## Goal

Every case the board fetch's ref-lock sweep handles has a test, so a
regression in `stranded`'s cleanup after a killed `git fetch` turns the suite
red instead of leaving a lock that fails the next fetch. No behaviour changes.

## Picture

```
fetch_board ─▶ git fetch ─┬─ git's own exit ─▶ no sweep          [T3]
                          └─ no exit (kill, wall, signal)
                               ├─ git dir unknown ─▶ warn + hint  [T6]
                               └─ clear_fetch_locks(.., now)
                                    linked worktree's git dir     [T4]
                                    search:  refs/tags            [T1]
                                      5 s: per directory          [T5a]
                                      5 s: per entry              [T5b]
                                    remove:  packed-refs.lock/new [T2]
                                      5 s: per file               [T5c]
```

Each `[T]` is a test; `now` is the one new parameter, the clock the two
5 s walls read.

## Non-goals

No change to what the sweep removes, says or how long it may take. No test
for a single filesystem call that blocks (the sweep does not cut one short).

## Code review

- relais: backend, lang:rust, unix (tui left out: no output change)

## Behaviour

Unchanged. `stranded` prints and removes what it did before.

## Phases

- [x] Phase 1 — clock seam and tests:
  `crates/greenlift/src/cli/programme/stranded/repository.rs`,
  `crates/greenlift/src/cli/programme/stranded/repository/tests.rs`,
  `crates/greenlift/tests/programme_stranded.rs`

1. `repository.rs`: `clear_fetch_locks` takes a third argument,
   `mut now: impl FnMut() -> std::time::Instant`, and reads it wherever it
   reads `Instant::now()` today. `fetch_board` passes
   `std::time::Instant::now`.
2. `repository/tests.rs` (T1, T2, T5 and T7 are plain filesystem tests and run on every platform; T3 and T4, their helpers and their `std::os::unix` imports are
   `#[cfg(unix)]`), direct calls to `clear_fetch_locks`:
   - T1 a nested `refs/tags/<dir>/<tag>.lock` is removed;
   - T2 `packed-refs.lock` and `packed-refs.new` are removed;
   - T7 with `refs/tags` a regular file, the failures name it and a lock under
     `refs/remotes/origin` is still removed;
   - in T1 and T2 a lock dated before `since` stays;
   - in T1 a fresh ref file that is not a `.lock`, beside the removed tag
     lock, stays;
   - T5, with a clock that answers `t0` for its first calls and later
     `t0 + 5 s` (the literal, so a longer wall fails the test): (a) expired at
     the first directory, with no ref directory on disk, says the search ran
     out (without the per-directory check nothing is said); (b) expired at the
     second entry of a directory holding two locks: one is removed, one stays,
     and the search is said to have run out; (c) expired at the second file of
     the removal: `packed-refs.lock` goes, `packed-refs.new` stays, and the
     removal is said to have run out; and a clock at `t0 + 4.999 s` removes
     everything and says nothing.
3. `repository/tests.rs`, through `fetch_board` with a stub command (fixture
   repositories and worktrees are built with `greenlift_core::git::git_command`,
   so an inherited `GIT_DIR` cannot point them at the real repository, set
   `GIT_CONFIG_GLOBAL=/dev/null` and `GIT_CONFIG_NOSYSTEM=1`, and commit with
   `-c user.name=t -c user.email=t@t`):
   - T3, T4 and the existing wall test reach `common_git_dir`, which inherits
     the environment: when `GIT_DIR` or `GIT_COMMON_DIR` is set, each re-runs
     itself (`std::env::current_exe()`, its own name, `--exact`) with both
     removed, asserts the child passed and ran one test, and returns before
     calling `fetch_board`;
   - T3 a stub that takes a lock and exits 1 leaves it (the error is
     `CommandEnd::Exit` with code 1, and the killed run's is `NotRun`); the same stub ending
     by `kill -9` of itself in the same repository loses it (the control that
     makes the test fail when the sweep is stubbed out);
   - T4 `Selected.dir` is a linked worktree; the stub ends by `kill -9` of
     itself, and the lock it leaves under the main repository's
     `refs/remotes/origin` is removed.
4. `programme_stranded.rs`, T6: a `git` stub whose
   `rev-parse --git-common-dir` exits 128 and whose board fetch ignores
   signals and hangs, after taking a ref lock and writing its pid to `hung`; `--quiet`, one SIGINT. stderr holds
   `could not look for ref locks the stopped fetch left:` followed by the
   `cannot lock ref` hint, once, and the lock stays. The warning line carries
   the cause (`git rev-parse exit 128`), and no `clearing the stopped fetch's
   ref locks` line is said, since no sweep runs.

## Decision log

- 2027-01-01 — a clock argument rather than an environment seam or a real
  5 s sleep, because the walls are checked between filesystem calls and no
  test can make one of those slow deterministically.
- 2027-01-01 — `decided-by: agent (ADR-0080)`: "non-zero exit leaves a fresh
  lock" is read as "the sweep does not run then", which is the code's rule; a
  stubbed sweep would also leave the lock, hence T3's control.

- 2027-01-02 — rebased on main, which had since added the `effects`
  argument, the `reftable` and `shallow.lock` sweeps, new warning wording and
  its own fetch tests: the clock is `clear_fetch_locks`'s fourth argument, the
  T5 call counts include the third ref directory, and main's fetch tests that
  reach `common_git_dir` re-run without `GIT_DIR` as T3 and T4 do.

## Verification

Phase 1:
- `cargo test -p greenlift stranded`, with `GIT_DIR` unset → the output lists
  each new T1 to T7 test by name as `ok`, none ignored or filtered out (T6 through a second run,
  `--test programme_stranded`).
- The same unit run with `GIT_DIR` set to a scratch repository holding a fresh
  `refs/remotes/origin/x.lock` → T3 and T4 are `ok` and that lock is still
  there.
- Mutation: `clear_fetch_locks` returning `(0, vec![])` → T1, T2, T3, T4 and
  T5 fail.
- Mutation: each of the three deadline checks removed in turn → its T5 test
  fails.
- Mutation: the `.lock` extension filter removed → T1 fails.
- Mutation: the `could not look for ref locks` warning and hint removed → T6
  fails.
- Mutation: the `read_dir` error arm made a bare `continue` → T7 fails.

## Outcome

Verified 2027-01-02 on the rebased tree: 31 `stranded::repository` unit tests
and 30 `programme_stranded` tests pass; with `GIT_DIR` set to a scratch
repository the unit tests pass and its lock stays; each mutation (stubbed
sweep, each deadline check, the `.lock` filter, the silent `read_dir` arm, the
unknown-git-dir warning) turns a test red.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=dd7cb6457e1d -->
