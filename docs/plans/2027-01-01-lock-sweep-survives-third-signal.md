---
status: done
branch: prog/fleet-orchestrator/dusty-saddle-a-third-signal-during-the-lock-sweep-can-leave-t
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/dusty-saddle-a-third-signal-during-the-lock-sweep-can-leave-t
plan-id: p-01MB9BH9PM9DG4WC0G3ZA856KB
---
# The board fetch's lock sweep survives a third signal

## Review panel
👉 **Decide:** none — approve if holding the read guard across the fetch and its sweep is enough.
📍 relais · 1 phase · 789 words · next: implement Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Verdicts:** 5 approve-with-changes; 6 carried; words 607 → 789 (×1.30, Codex's high edit exempt).
**Changed by review:** sweep line and warnings unquiet; guard dropped before writing; feature file amended.
📄 Full reviews: [2027-01-01-lock-sweep-survives-third-signal.reviews.md](2027-01-01-lock-sweep-survives-third-signal.reviews.md)

## Goal

After a second signal of the same kind kills `stranded`'s board fetch, the
fetch's read guard (`interrupt::reading()`) is dropped, so the process no
longer defers a repeat. The ref-lock sweep that follows
(`clear_fetch_locks`) then runs unguarded: a third signal ends the process
by that signal before the sweep removes `<ref>.lock`, and the next fetch
trips on it ("cannot lock ref"). The sweep is also silent while it runs, and
its warnings go through `Context::say`, which `--quiet` hides. After this
change a third signal during the sweep leaves no lock, the sweep says on
stderr that it runs, and its warnings print under `--quiet`.

## Picture

```
SIGINT #1 ─▶ fetch gets SIGTERM (grace 1 s)
SIGINT #2 ─▶ fetch group killed; read guard dropped
             today: sweep unguarded ── SIGINT #3 ─▶ process dies, lock stays
             after: fetch_board holds its own reading() guard across the
                    fetch and the sweep ── SIGINT #3 is only recorded
                    ─▶ sweep removes the lock ─▶ exit 130
```

The guard now spans the sweep, so the third signal no longer ends the
process before the lock is gone.

## Steps

1. `crates/greenlift/src/cli/programme/stranded/repository.rs`,
   `fetch_board`: take `interrupt::reading()` before `output` and hold it
   until the sweep ends, so a repeat signal during the sweep is only
   recorded. Drop it explicitly right after `clear_fetch_locks` returns,
   before the count and the warnings are written, so a blocked stderr
   there does not keep repeats deferred. The sweep is bounded (`SWEEP_WALL` twice, about 10 s, except a
   filesystem call that blocks), so the deferral is bounded too. With a
   blocked call, a repeat no longer ends the process and only SIGKILL does;
   this is accepted. After it
   returns, `stranded` sees the pending signal and exits 130/143 as today.
2. Same function: before the sweep, say `<name>: looking for ref locks the
   stopped fetch left; a repeated signal waits until this ends` through
   `crate::cli::ctx::say(said_line(…))`, whatever `--quiet` says, because the
   first-signal line promised that a repeat quits once git ends. The line is
   written from a helper thread that the sweep does not wait for; the thread
   is joined after the guard is dropped, so a stderr that blocks never keeps
   repeats deferred and the lines keep their order. The removal count stays on
   `Context::say`. The two warnings (`could not look for ref locks …`, `a
   ref lock stays: …`) print through `crate::cli::ctx::say(said_line(…))`,
   whatever `--quiet` says, as the pass's causes already do. After them,
   print once: `<name>: remove the ref locks said above once no git runs
   there, or the next fetch fails with "cannot lock ref"`.
3. Test seam `GREENLIFT_TEST_SIGNAL_IN_LOCK_SWEEP` (`INT` or `TERM`), in
   the pattern of `GREENLIFT_TEST_INTERRUPT_AFTER_RESERVE`: at the start of
   the sweep, inside the guard, the process sends itself that signal with
   `kill` and waits 200 ms for the handler. Without the guard of step 1,
   that signal (a third one) ends the process, so the test is red before
   the fix and green after.
4. `crates/greenlift/tests/programme_stranded.rs`: `signal_hung` gains a
   hook to add arguments and environment to the command. Two tests on the
   existing `a_git_that_ignores_sigterm_in_its_fetch` wrapper:
   (a) two SIGINTs and the seam set to `INT`: exit 130, the running line on
   stderr, no `*.lock` left, and a plain `git fetch` exits 0;
   (b) `--quiet`, one SIGINT, and a wrapper that makes the lock's directory
   read-only before it hangs: stderr holds `a ref lock stays` under
   `--quiet` (skipped when run as root, where the mode does not hold);
   a `Drop` guard restores the directory's mode, so a panic inside
   `signal_hung` restores it too, before the world is dropped.
5. `crates/greenlift/tests/it/feature_map.rs`: add
   `crates/greenlift/src/cli/programme/stranded/repository.rs:interrupt::reading()`
   to `STOP` (17 rows), and the same entry to the feature's `code:`.
   `features/stop-a-running-command.md`: a rule that a repeated signal
   during the lock sweep is only recorded, and the quiet rule; the
   `second-stop-signal-with-no-git-read` trigger and its matching rule gain
   "and no lock sweep is under way". The `interrupt::reading()` doc in
   `crates/greenlift-core/src/procs.rs` names the sweep as a holder.
   `changes/lock-sweep-survives-third-signal.md`.

## Phases
- [x] Phase 1: steps 1 to 5 —
  `crates/greenlift/src/cli/programme/stranded/repository.rs`,
  `crates/greenlift/tests/programme_stranded.rs`,
  `crates/greenlift/tests/it/feature_map.rs`,
  `crates/greenlift-core/src/procs.rs`,
  `features/stop-a-running-command.md`,
  `changes/lock-sweep-survives-third-signal.md`.

## Verification

- `cargo test -p greenlift --test programme_stranded` (2027-01-01): 27 passed,
  the two new tests included.
- Test (a) with the `interrupt::reading()` line replaced by `()`: observed
  exit by signal (`status.code()` None) at the third SIGINT, the sweep line
  printed and nothing after it; restored: passes, lock gone, exit 130.
- Test (b) with only the `warn` closure sent through `Context::say` (the
  sweep line unchanged): observed the assertion "the warning under --quiet"
  failing; restored: passes.
- `cargo test -p greenlift --test it feature_map` (3 passed),
  `cargo test -p greenlift --bin greenlift stranded` (28 passed),
  `cargo clippy -p greenlift -p greenlift-core --all-targets -- -D warnings`
  and `cargo fmt --all --check` exit 0. The rest is left to CI.

## Decision log

- 2027-01-01: test (b) makes the lock that stays a directory named
  `packed-refs.lock`, which `remove_file` refuses whoever runs it, root
  included, instead of a read-only directory with a root skip: the
  ban-terms gate refuses that skip, and the test now holds everywhere.
- 2027-01-01: after implementation review, the sweep line reads
  `<name>: clearing the stopped fetch's ref locks` plus `; a repeated
  signal waits` only when a signal stopped the fetch; the hint reads `if
  the next fetch fails with "cannot lock ref", remove the .lock file it
  names once no git runs there` and also follows `could not look …`; the
  first-signal line says a repeat quits once git ends and its ref locks are
  cleared; a failed helper spawn says the line after the guard drops; the
  test seam accepts only `INT` and `TERM`; `clear_fetch_locks` checks the
  search deadline before each directory (Codex's carried finding).

## Implementation review

- implementation-review (opus): approve-with-changes, then delta; fixed: join reason on its line, spawn fallback, Verification results, Decision log, feature rule split.
- backend, lang:rust, unix (sonnet): approve after the delta; fixed: hint on could-not-look, seam only INT/TERM, first-signal line names the lock clearing.
- tui (sonnet): approve-with-changes; fixed: conditional repeat clause, hint; deliberate: line widths over 80 (stranded lines carry paths already), `a ref lock stays` wording.
- Codex's carried plan finding fixed: the search deadline is checked before each directory.

## Non-goals

- The `rev-parse` before the fetch (the dotted-lamp ticket's work), the
  fetch's grace and its wall.
- A fourth and later signal during the sweep: recorded too, the sweep is
  bounded.

## Code review
- relais: backend, lang:rust, unix, tui

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=944d49b53906 -->
