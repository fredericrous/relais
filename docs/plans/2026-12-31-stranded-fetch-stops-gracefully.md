---
status: done
branch: prog/fleet-orchestrator/keen-silo-programme-load-and-stranded-git-calls-sigkilled
repos: [greenlift]
adrs: []
ticket: relais:fleet-orchestrator/keen-silo-programme-load-and-stranded-git-calls-sigkilled
plan-id: p-01MB6ZZ11T9XMR2XGRWEAW08PP
---
# Stranded's fetch stops gracefully

## Review panel

📍 greenlift · 1 phase · 690 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 4 approve; 2 carried (codex); words 546 → 690 (×1.26).
👉 **Decide:** none, approved with the programme.
**Changed by review:** hook installed after the ref delete and exec'd; lock seen before the signal; stderr asserted; remaining SIGKILL paths named.

## Picture

```
1st Ctrl-C during `stranded`'s board fetch (git holds refs/…/main.lock)
  today: SIGKILL to git's group ──▶ main.lock stays ──▶ next fetch fails
  after: SIGTERM, 1 s, kill ──▶ git drops its lock ──▶ next fetch works
```

The picture shows the first signal during `stranded`'s board fetch, today and after.

## Goal

A first SIGINT or SIGTERM to `greenlift programme stranded` while its board
fetch updates refs no longer leaves a `*.lock` behind that makes the next
`git fetch` in that checkout fail with "cannot lock ref".

## Finding (reproduced, git 2.56.1)

On a scratch repository a `reference-transaction` hook held `git fetch origin
--prune` at `prepared`, when its ref locks are taken. SIGKILL to the fetch's
process group left `refs/remotes/origin/master.lock`, and the next `git fetch`
exited 1 ("cannot lock ref … File exists"). SIGTERM to the group left no lock
and the next fetch exited 0: git removes its lock files on SIGTERM and SIGINT,
never on SIGKILL.

Which first-signal kills write something:

- The programme load's fetch (`load/fetch.rs`) already gets SIGTERM, 2 s, then
  SIGKILL, and `a_fetch_past_the_backstop_is_stopped_and_leaves_no_lock` and
  `a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock` hold it. No change.
- The load's other `git` calls are reads started through
  `greenlift_core::git::git_command`, which sets `GIT_OPTIONAL_LOCKS=0`, so
  `git status` takes no `index.lock`. The one that writes, `merge-tree
  --write-tree` in `load/branches.rs`, writes loose objects through temporary
  files renamed into place, which take no lock file; a kill leaves at most a
  `tmp_obj_*` that `git gc` prunes. No change.
- `stranded`'s step fetch (`stranded/act.rs`, `fetch origin <default>`) and
  the reap's fetches already run as guarded reads (`Runner::read`: SIGTERM to
  the group, 1 s, then SIGKILL). No change.
- `stranded`'s board fetch (`cli/programme/stranded/repository.rs`, `fn
  output`) runs through `RealProbes.run`, whose cancel kills the group at once.
  This is the defect.

## Steps

1. `crates/greenlift/src/cli/programme/stranded/repository.rs`: `output` runs
   its command with `RealProbes.read` instead of `.run`, so the board fetch is
   a guarded read. `ReadFailure::Interrupted` and `ReadFailure::Failed(cause)`
   become `CommandEnd::NotRun("interrupted")` and `CommandEnd::NotRun(cause)`;
   the pass already tells an interrupted read by `context.should_stop()`, so
   what it prints and exits with is unchanged. `output` is the board fetch's
   only caller.
2. `crates/greenlift/tests/programme_stranded.rs`: a test that first
   deletes the remote-tracking ref of a pushed branch (not `origin/main`) so
   the board fetch must recreate it, then installs a `reference-transaction`
   hook in the clone that, only when `$1` is `prepared`, records its pid and
   `exec`s `sleep 60` (so the pid is the sleep's), runs `programme stranded --yes`, sends SIGINT to greenlift
   alone once the hook runs and the ref's `.lock` is seen to exist, and asserts exit 130, the hook's `sleep` gone,
   no `*.lock` under the clone's `.git` top level and `refs/`, and a plain
   `git fetch origin` (hook removed) exits 0. It also asserts that stderr has
   the `interrupted; no further step was started` line and neither `next:`
   nor "failed", so the interrupted fetch is not reported as a failed
   repository. It shares the spawn, signal and wait harness of
   `a_signal_during_a_hung_step_read_defers` (a helper keeping the `SIG_DFL`
   `pre_exec` and the 5 s bound). It fails before step 1.
3. `features/stop-a-running-command.md`: the guarded-read rule gains a
   sentence saying `stranded`'s board fetch is one (the rule lists no reads today) (no new row: `fn
   run_read_with_timeout(` already covers it).
4. `changes/stranded-fetch-stops-gracefully.md`: one paragraph, in the shape of
   `changes/second-signal-load-git.md`. It says the first signal is what this
   fixes: a second one during the 1 s grace kills git at once and can still
   leave a lock.

## Phases
- [x] Phase 1: the board fetch becomes a guarded read, with its test, its
  change note and the feature file's rule (steps 1 to 4):
  `crates/greenlift/src/cli/programme/stranded/repository.rs`,
  `crates/greenlift/tests/programme_stranded.rs`,
  `changes/stranded-fetch-stops-gracefully.md`,
  `features/stop-a-running-command.md`

## Verification

- The new test fails on `origin/main` (lock left) and passes after step 1.
- `cargo test -p greenlift --test programme_stranded`, then `make check`.

Results (2026-12-31):

- `a_sigint_…` and `a_sigterm_while_the_board_fetch_holds_its_ref_locks_leaves_no_lock`
  on the old `repository.rs`: both fail, `refs/remotes/origin/chore/green.lock`
  left. After step 1: both pass; the SIGINT test passed 20 runs of 20.
- On the final base 197e55485a (after sour-snail): `cargo test -p greenlift
  --test programme_stranded` (22 tests) and `cargo clippy -p greenlift
  --all-targets -- -D warnings` exit 0.
- `make check`: stops at `lint-tools` on this host (greenspotter 0.25.0 found,
  0.24.0 pinned; the open eerie-magpie). Three of its gates ran on base
  4cae36825c: `cargo fmt --all --check`, `cargo clippy --all-targets -- -D
  warnings` and `cargo test -p greenlift`, all exit 0 (2705 s). Not run here,
  left to CI: `greenspotter check`, the cycle and probe scripts, the other
  crates' tests, `msrv`, `audit` and `plugin`.

## Non-goals

- The second signal's handling (ticket brisk-lens, merged).
- Fetches of commands that do not defer signals.
- A board fetch killed at its 2-minute wall, or by a second signal of the same
  kind during the 1 s grace: both SIGKILL and can still leave a lock.

## Code review
- greenlift: backend, lang:rust, unix (tui left out: no output change)


## Full reviews (reference)

Round 1 (all sonnet): backend approve-with-changes (2 low; 54k, 74 s);
lang:rust approve-with-changes (2 medium-low test-recipe fixes, 2 low; 44k,
65 s); tui approve-with-changes (2 low; 43k, 34 s); unix approve-with-changes
(1 medium, 1 low; 30k, 39 s). Accepted: tui#1, tui#2, lang:rust#1-3,
backend#1-2; unix#1, unix#2 and lang:rust#4 were duplicates applied through
lang:rust#1 and backend#1.

Round 2: backend, lang:rust, tui, unix approve, every round-1 finding
resolved, nothing new.

Codex (high effort): approve-with-changes, carried into implementation:
1. [medium] The 1 s grace itself can expire before git has cleaned up: the
   change note says the first signal gives git up to 1 s, not a guarantee.
2. [medium] Test SIGTERM/143 as well as SIGINT/130, a fresh fixture each.
<!-- panel: repos=greenlift adds= reviewers=backend,lang:rust,tui,unix body-sha=f3538f225e2d -->
