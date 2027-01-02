---
status: done
branch: prog/fleet-orchestrator/decent-nettle-the-lock-sweep-does-not-clear-reftable-and-shall
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/decent-nettle-the-lock-sweep-does-not-clear-reftable-and-shall
plan-id: p-01MB9A7N7WQRS5RK3FTZYK5T3A
---
# The board fetch sweeps reftable and shallow locks

## Review panel

👉 **Decide:** none — approve if sweeping `reftable/*.lock` is worth its wider risk after a killed fetch.
**Changed by review:** real-git check for both locks; backdated `shallow.lock` case; reftable risk stated.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Verdicts:** R2 2 approve, 2 approve-with-changes; codex 1 medium carried; words 401 → 499 (×1.24).
📄 Full reviews: [reviews](2027-01-01-board-fetch-sweeps-reftable-shallow-locks.reviews.md)

## Picture

```
board fetch is SIGKILLed (grace out | 2nd signal | wall)
  <git common dir>/
    refs/remotes/origin/**.lock   swept today
    refs/tags/**.lock             swept today
    packed-refs.lock, .new        swept today
    reftable/*.lock               added (else "cannot lock references")
    shallow.lock                  added (else deepening is blocked)
  only files modified since 2 s before the fetch started are removed
```

The sweep keeps its trigger and age limit and gains two lock places.

## Goal

`stranded`'s board fetch removes the `reftable/*.lock` and `shallow.lock` files
a killed fetch left, as it already does for ref locks, so the next fetch does
not fail on them.

## Non-goals

- Locks a fetch takes elsewhere (`config.lock`, commit-graph and maintenance locks).
- Changing when the sweep runs, its 5 s limits or its 2 s clock slack.
- The temporary pack and table files a killed fetch leaves: they block nothing.

## Code review

- relais: backend, lang:rust, unix (tui left out: one message word changes)

## Behaviour

Measured on 2027-01-01 with git 2.56.1, killing a real fetch in a scratch
clone: a fetch stalled with `shallow.lock` or `reftable/tables.list.lock` held
removes it on SIGTERM and leaves it on SIGKILL; after a leftover
`tables.list.lock` the next fetch fails with "cannot lock references".

After the change, a board fetch ended without its own exit removes, besides the
ref locks, every `*.lock` under `<git common dir>/reftable` and
`<git common dir>/shallow.lock` modified since the fetch started. The messages
say "lock(s)" instead of "ref lock(s)", since `shallow.lock` is not a ref lock.

Risk, as with the ref locks today: a concurrent git's fresh lock in the same
checkout can be removed too. With reftable, `tables.list.lock` is taken by every
ref write of every worktree, so that risk is wider there; removing a live
writer's `tables.list.lock` can lose or corrupt updates to the whole ref stack,
not one ref. It exists only after a
killed fetch; no repository found on the Mac host uses reftable.

## Phases

- [x] Phase 1: add the two lock places to `clear_fetch_locks` in
  `crates/greenlift/src/cli/programme/stranded/repository.rs` and its doc
  comments and messages; one wall test per new lock in
  `crates/greenlift/src/cli/programme/stranded/repository/tests.rs` (a stub
  `git` takes the lock and ignores SIGTERM, creating `reftable/` first; an old
  `reftable/*.lock` beside it stays; for `shallow.lock`, one fixed path, a
  second case backdates it, the stub leaves it untouched and it stays); state
  it in `features/stop-a-running-command.md` and
  `changes/board-fetch-clears-stale-lock.md`.

## Verification

- Phase 1: the two new tests fail without the sweep change and pass with it; the
  existing `programme_stranded` tests and stranded unit tests pass;
  `cargo clippy -p greenlift --all-targets -- -D warnings` and
  `cargo fmt --all --check` exit 0.
- Phase 1, real input, once on the final tree: in a scratch shallow clone, the
  built `greenlift programme stranded` kills a board fetch that holds
  `shallow.lock` and ignores SIGTERM; then real `git fetch --deepen=1` exits 0.
  Without the change it fails with `shallow.lock': File exists`. The same with
  a reftable clone and `reftable/tables.list.lock`, then a real `git fetch`.

Observed on 2027-01-01, on the tree rebased onto d190c75575:

- New unit tests: with the sweep change, `stranded::repository` 18 passed;
  with the two new places removed, the reftable and shallow tests fail.
- `programme_stranded` 29 passed, `--test it feature_map` passed, clippy with
  `-D warnings` and `cargo fmt --all --check` exit 0.
- Real input, by a temporary test that was not committed (the built binary,
  real git 2.56.1, a `git` stub holding the lock in the board fetch, one SIGINT;
  the ref the fetch must write was deleted first, in place of an upstream
  commit): both passes said `removed 1 lock(s)`, then `git fetch origin`
  (reftable) and `git fetch --deepen=1 origin` (shallow) exited 0. Without the
  change they failed with `cannot lock references` and
  `shallow.lock': File exists`.

Observed on 2027-01-02, rebased onto bdd038559d, after the review fixes:
clippy with `-D warnings` and `cargo fmt --all --check` exit 0; the
`stranded::repository` unit tests and `programme_stranded` pass. The real-git
check was not repeated: the sweep code is unchanged since it ran.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=1d4af44609a5 -->

## Implementation review

- implementation-review: approve-with-changes twice; note and hint fixed; deliberate: no `## Features` section, Phase 1 names the file. 139k, 57s.
- backend: approve (delta); deliberate: shared sweep gap stated, not widened. 95k, 64s.
- lang:rust: approve-with-changes (delta); `set -e` fixed; deliberate: `reap`'s test stub, outside this change. 78k, 49s.
- unix: approve (delta); hint fixed. 71k, 24s.
