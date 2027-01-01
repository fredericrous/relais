---
status: done
branch: prog/fleet-orchestrator/russet-cart-reap-and-the-forge-reads-guarded-fetches-keep-th
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/russet-cart-reap-and-the-forge-reads-guarded-fetches-keep-th
plan-id: p-01MB9NEDH49PSS62F9DSWRNBYP
---
# Reap and stranded fetches clear their locks

## Review panel

👉 **Decide:** none — approve if the board fetch's merged mtime rule is good enough for reap and stranded too (drive: decided-by agent).
**Changed by review:** no sweep on any `RunError` or a refused group kill (Codex); symlinked roots refused; routing and real-runner tests.
📍 relais · 1 phase · 1290 words · next: land the plan, implement Phase 1. Panel: backend, lang:rust, tui, unix (rounds 1, 2 and a delta); codex (high effort): rework, 2 of 3 applied.
**Verdicts:** 4 approve-with-changes; words 919 → 1290 (×1.40): growth past ×1.25 is the accepted test, guard and safety additions, decided-by agent in the drive; lows and the hint wording carried.
📄 Full reviews: [2027-01-01-reap-and-stranded-fetches-clear-locks.reviews.md](2027-01-01-reap-and-stranded-fetches-clear-locks.reviews.md)

## Goal

The guarded `git fetch` reads of `greenlift-programme` have the SIGKILL paths
the board fetch had (spicy-jar, PR #1887): git outlasting the 1 s grace after
the first signal, a second signal during the grace, and the wall, which kills
at once. Git removes its lock files only on SIGTERM and SIGINT, so each path
can leave `refs/remotes/origin/<branch>.lock`, which the next fetch trips on.
The sites are:

- `reap`'s fetch (`programme/reap.rs`, `git fetch origin`);
- the lossless reap's fetch (`programme/reap/lossless.rs`, `git fetch --prune origin`);
- `stranded`'s fetch of the base while it acts on a branch, next to the forge
  client's reads (`programme/stranded/act.rs` `fetch_base`, `git fetch origin <default>`).

The forge client's own reads (`stranded/forge.rs`) run `gh`, `curl`,
`git config` and `git remote get-url`, and the merge line's reads run
`git config` and `git ls-remote`: none takes a ref lock, so none needs a sweep.

After this change each of the three fetches, when it ended without git's own
exit, removes the ref locks modified since it started, as the board fetch does.

## Picture

```
Runner::fetch(args)              (default: Runner::read("git", args))
  Real / RealProbes:
    rev-parse --git-common-dir -- signal pending? --> Interrupted, no fetch
    reading guard taken
    run_read_with_timeout(git fetch ...)
      Exited(0) | Exited(n) no signal | spawn error --> as today, no sweep
      Cancelled | TimedOut | Signalled | Exited(n)+signal
        --> fetch_locks::clear(git dir, start - 2 s), then guard dropped
        --> stderr: removed N / a lock stays + hint
```

The picture shows the one path every guarded fetch takes: which ends of the
fetch start the sweep, and that a repeated signal waits until it is done.

## Steps

1. `crates/greenlift-programme/src/programme/fetch_locks.rs` (new): the
   sweep, ported from `stranded/repository.rs`'s `clear_fetch_locks` as it is
   on main (the same roots, `CLOCK_SLACK` 2 s, `SWEEP_WALL` 5 s each for search
   and removal, no symlink following, each failure said), with one change:
   a search root, or a directory between the git directory and it
   (`refs`, `refs/remotes`), that is a symlink is not searched and is said,
   so nothing outside the git directory is removed (a test with a symlinked
   `refs/remotes/origin` keeps the fresh lock it points at). `stranded`'s board
   fetch keeps its own copy in this PR: three open sibling tickets
   (hidden-bean, limber-cork, the reftable/shallow plan) edit it now, and
   moving it under them would conflict; the merge onto this module is a
   leftover.
2. `crates/greenlift-programme/src/programme/say.rs`: `shown(text)`, the
   control-character escape `shown_path` already does, for a line's free text.
3. `crates/greenlift-programme/src/programme/reap.rs`: `Runner::fetch(args,
   cwd, wall)`, whose default is `read("git", args, …)`, so every test stub
   keeps working unchanged. `Real` and `RealProbes` override it with
   `fetch_process`, which:
   - resolves the common git directory first (a guarded run,
     `PROBE_WALL`), and starts no fetch when a signal is pending after it;
   - holds an `interrupt::reading()` guard across the fetch and its sweep, so
     a repeated signal is only recorded until the locks are cleared;
  - before sweeping, says "clearing the stopped fetch's ref locks" (plus "; a
    repeated signal waits" when a signal is pending), from a thread the sweep
    does not wait for, joined after the guard drops (as `fetch_board` does);
   - sweeps when the fetch `Ended` as `Cancelled`, `TimedOut` or `Signalled`,
     or `Exited` non-zero with a signal pending (the board fetch's rule); a
     plain own exit sweeps nothing, and neither does any `RunError` (a spawn
     error never started git, and a wait or reader error gives no proof the
     group is dead) nor a `ProcessEnd` whose `group` is `GroupKill::Refused`:
     those keep the locks and say the hint; a unit test drives the decision
     with a `Refused` end;
   - drops the guard, then says on stderr, through `say`, each line prefixed `greenlift: <checkout path>:` (`shown_path(cwd)`), the locks removed
     and each that stays, with the hint to remove the named `.lock` by hand
     once no git runs there; a git directory that could not be resolved is
     said the same way; all of these lines, "removed N" included, print even
    under `--quiet`, because files were deleted;
   - returns what `read_process` returns today (`read_code`).
   The core takes the program, the cancel flag and the pending-signal read (a
   closure, asked after `rev-parse` and again after the fetch) as arguments,
   so a test passes a stub by path, its own `AtomicBool` and its own signal.
4. Call sites: `reap.rs`, `reap/lossless.rs` and `stranded/act.rs`
   `fetch_base` call `runner.fetch(…)` instead of `runner.read("git", …)`.
5. Tests, in `reap.rs`'s test module, with a stub `git` that takes a ref lock
   in a real repository, and a lock backdated an hour that must stay:
   - the wall: the stub ignores SIGTERM, a 2 s wall kills it: the fresh lock
     is gone, the old one stays, the result is `Failed`;
   - the grace: the stub ignores SIGTERM, a local cancel flag is raised once
     it holds the lock; the 1 s grace runs out and the group is killed: the
     lock is gone, the result is `Interrupted`. The second-signal path kills
     the group sooner and ends as the same `Cancelled`, so it takes the same
     sweep; it is not raised in-process (the signal counts are global);
   - an own exit: the stub takes the lock and exits 1: the lock stays (git
     owns its cleanup on its own exit; a stub standing for a git that did
     not clean up shows nothing is swept);
   - a spawn failure (no such program): nothing is swept;
   - a signal pending only after the fetch, the stub exits 1: the lock is
     gone, the result is `Interrupted`;
   - a signal pending after `rev-parse`: the stub never runs, the result is
     `Interrupted`;
   - `fetch_locks`: a fresh lock under `refs/tags` and `packed-refs.lock` go,
     a stale one stays, a missing root is no failure;
   - routing: the existing `Runner` stubs of `reap`, `reap/lossless` and
     `stranded`'s pass override `fetch` to record it, and one test each
     asserts its site went through `fetch`;
   - the overrides: for `Real` and `RealProbes`, real git in a repository
     whose `remote.origin.uploadpack` takes the ref lock and then runs
     `sleep 30`, and a 5 s wall: `fetch` removes the lock.
6. `features/stop-a-running-command.md`: the rule names the three fetches
   beside the board fetch, and the `code:` rows (and the feature map test's
   copy) name `fn fetch_process(`; the `second-stop-signal-with-no-git-read`
   trigger, the repeated-signal rules and the `interrupt::reading()` doc comment
   (`crates/greenlift-core/src/procs.rs`) name these sweeps too; a `changes/`
   fragment says it. `reap`'s first-signal line (`cli/programme/reap.rs`)
   becomes "repeat quits once git ends and its ref locks are cleared".

## Phases
- [x] Phase 1: steps 1 to 6 (`crates/greenlift-programme/src/programme/fetch_locks.rs`, `crates/greenlift-programme/src/programme/say.rs`, `crates/greenlift-programme/src/programme/reap.rs`, `crates/greenlift-programme/src/programme/reap/lossless.rs`, `crates/greenlift-programme/src/programme/stranded/act.rs`, `crates/greenlift/src/cli/programme/reap.rs`, `features/stop-a-running-command.md`, `crates/greenlift/tests/it/feature_map.rs`, `crates/greenlift-core/src/procs.rs`, `changes/reap-fetch-clears-stale-lock.md`).

## Verification

Results, 2027-01-02, input → expected → actual:

- Real run: a real `git fetch origin` against a real bare origin. Its configured upload-pack takes `refs/remotes/origin/chore.lock`, then sleeps. It is killed at a 5 s wall through `Real` and through `RealProbes` (`the_real_runners_fetch_through_the_sweep`). Expected: the fetch fails, the lock is gone, and a backdated `old.lock` stays. Actual: as expected, for both runners.
- `cargo test -p greenlift-programme --lib -- reap::fetch` (8 tests: wall, grace, own exit, late signal, early signal, spawn failure, the keep decision, the real runners). Expected: all pass. Actual: 8 passed on 3c02a883b.
- The same tests with the sweep call removed from `fetch_with`. Expected: the sweep-dependent tests fail. Actual: 4 failed (wall, grace, late signal, real runners) and 4 passed. The file was restored byte for byte (`cmp`).
- `cargo test -p greenlift-programme --lib`. Expected: all pass. Actual: 1010 passed before the review fixes. After them, the `reap::`, `fetch_locks` and `stranded::pass` subset (the routing tests included) passed, 121 tests.
- `cargo test -p greenlift --test it feature_map`. Expected: pass. Actual: 3 passed.
- `cargo clippy -p greenlift-programme -p greenlift --all-targets -- -D warnings` and `cargo fmt`. Expected: clean. Actual: clean, and the commit gate's clippy passed on each commit.
- The routing tests were not checked by reverting a call site. By construction, a site left on `read` makes its `fetched` count 0.

## Non-goals

- The launch's catch-up fetch, the programme load's fetch and `reclaim`'s
  `quiet_git` fetch: not `reap` or the forge reads; each is a leftover.
- A `programme reap` signal test through the binary (a repeat during the sweep, exit 130, no lock): no reap harness exists; a leftover.
- Proving that a fresh lock is the stopped fetch's own (Codex's finding 1): the sweep keeps the board fetch's merged rule (modified since the start, a concurrent git's lock included), since a lock left fails every later fetch while one removed fails at most that concurrent update; decided-by: agent (ADR-0080), and a `grilling` leftover covers both sweeps.
- Merging the board fetch's sweep onto `fetch_locks`: a leftover, after its
  siblings land.

## Code review
- relais: backend, lang:rust, unix (tui left out: two new stderr lines, no view or prompt change)

## Decision log

- The core lives in `reap/fetch.rs`, not in `reap.rs`: `reap.rs` was already about 1,470 lines. `reap.rs` holds only the trait method and the overrides.
- `Runner::fetch` keeps its default (`read`). Removing it would need a `fetch` in about ten test stubs across two crates. The trait doc says that a wrapper forwards it, and the one production wrapper (`LockFree`) does. decided-by: agent (ADR-0080).
- Codex's ownership finding is kept as the board fetch's rule (see Non-goals). decided-by: agent (ADR-0080).
- The tui seat's carried finding on the kept-lock lines is done. A spawn error and an own exit say nothing. A wait or reader error and a refused group kill say "ref locks not cleared: <why> (git may still be running)" plus the hint. The tui seat's carried finding on the symlink wording is done as "a ref lock may stay: <path>: a symlink; not searched for ref locks".

## Implementation review

- implementation-review (opus): round 1 approve-with-changes, 3 blocking. `result` renamed and the duplicated sweep's `holds-until` added; feature wording fixed; closing here. Delta: the real-runner observation, fixed in 3c02a883b. Confirming Delta: approve-with-changes, one low plan-text finding, fixed here. 119k + 75k + 50k, 86 s + 50 s + 44 s.
- backend (sonnet): round 1 approve-with-changes. Test timing fixed in 3c02a883b after a missed replace; trap order fixed; the `fetch` default is deliberate. Confirming Delta: approve. 83k + 30k + 21k.
- lang:rust (sonnet): round 1 approve-with-changes. Exhaustive `RunError` match, private items and a unix-only test file, all fixed; the `fetch` default is deliberate. Delta: approve. 81k + 24k.
- unix (sonnet): round 1 approve, no findings, 83k, 40 s.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=882d66ee9b9b -->
