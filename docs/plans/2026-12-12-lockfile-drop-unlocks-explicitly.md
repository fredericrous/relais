---
status: done
plan-id: p-01M9NWH6E3N7QFB53XD8MEZFRD
branch: prog/follow-ups/f100-lock-drop-unlock-explicit
repos: [relais]
ticket: relais:follow-ups/f100-lock-drop-unlock-explicit
---
# LockFile drop unlocks explicitly

## Review panel

👉 **Decide:** none — approve if an explicit unlock at drop is the whole change.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** dup-based non-ignored test, Windows compile check, caller audit, pinned test command.
**Verdicts:** 4 approve in round 2 (3 approve-with-changes in round 1); 3 carried (`OwnedFd` for the dup, test rename, crate prefixes); words 195 → 394.
📄 Full reviews: [2026-12-12-lockfile-drop-unlocks-explicitly.reviews.md](2026-12-12-lockfile-drop-unlocks-explicitly.reviews.md)

## Picture

```
holder drops LockFile
  before: close(fd) ........ copy in forked child keeps flock until exec
  after : flock(LOCK_UN), then close(fd): every copy is released
```

The picture shows that an explicit unlock frees every fork-copied descriptor at drop.

## Goal

`LockFile` releases its lock at drop, not at the close of the last
fork-copied descriptor. A child another test forks while a holder owns the
lock no longer keeps it held until exec.

## Non-goals

No change to any `try_acquire` caller; no new API. Audited: no caller keeps a lock alive through a duplicated or inherited fd (no `forget`, `into_raw_fd` or `try_clone` of a `LockFile`; spawns are close-on-exec).

## Code review

- relais: backend, lang:rust, unix

## Behaviour

`impl Drop for LockFile` calls `imp::unlock`: `flock(LOCK_UN)` on Unix (it
acts on the open file description, so every forked copy is released at once),
`UnlockFile` of the same byte range (offset 0/`TOKEN_OFFSET_HIGH`, length 1/0, one shared module constant) on Windows, called from `drop` while the file is still open (one contract; no fork-copy
window there). Errors are ignored (never printed): the close that follows releases anyway.

## Phases

- [x] Phase 1 — `crates/greenlift-core/src/procs.rs`: the `Drop`, `imp::unlock`
  on both platforms, both `LockFile` doc comments (the fork caveat and `try_acquire`) rewritten, the notes at `notify/tests.rs:88` and `claim/store.rs:29` checked and kept or reworded; `findReferences` on `LockFile` confirms nothing moves its field out; each `unsafe` block carries a SAFETY comment;
  `crates/relais/src/prune.rs`: the `#[ignore]` repro asserts the prune runs
  right after the holder drops, with no retry and no release of the child, and a failure message that names the cause (`LockFile::drop` must call `imp::unlock`);
  the retry note in `procs.rs` tests is dropped;
  `docs/programmes/follow-ups/f100-lock-drop-unlock-explicit.md`: Resolution.

## Verification

- `cargo test -p greenlift-core procs` passes, including a new non-ignored test: acquire a `LockFile`, `libc::dup` its fd (a fork copy), drop the `LockFile`, and `try_acquire` on the same path returns `Some` while the dup is open (on main it returns `None`).
- `cargo check --target x86_64-pc-windows-msvc -p greenlift-core` compiles the `UnlockFile` path (the `windows-sys` feature is present); not run here, see Outcome.
- `cargo test -p relais --lib prune::tests::a_lock_copy_held_by_a_forked_child_does_not_block_prune_after_drop -- --ignored --exact` reports `1 passed` (not `0 tests`) with the child still paused (before: it read `Held`; renamed from `..._reads_as_held`).
- `cargo test -p relais --lib` passes, bar a flake that also passes alone (see Outcome).

## Outcome

Observed before the push:
- `cargo test -p greenlift-core --lib procs`: ok, including the new `drop_releases_the_lock_while_a_descriptor_copy_is_open`.
- The renamed ignored repro (`..._does_not_block_prune_after_drop`, `--ignored --exact`): `1 passed`, child still paused.
- `cargo clippy -p greenlift-core -p relais --all-targets -D warnings`: ok.
- `cargo test -p relais --lib`: 1541 passed, 1 failed (`ipc::tests::a_missing_endpoint_is_not_found_and_a_stale_one_is_refused`); it passes alone, and no code of this change touches ipc.
- Windows: `cargo check --target x86_64-pc-windows-msvc` fails here building `libsqlite3-sys` (no cross C headers), before reaching this crate; the `UnlockFile` path is therefore unverified in this session and is checked by the Windows CI job on the PR.

## Implementation review

- implementation-review (opus): approve-with-changes, then Delta: fixed same-line reasons, plan verification worded as observed; Windows unlock comment moved on-line after the delta.
- backend, unix (sonnet): approve; lang:rust: approve-with-changes, delta approve (release drops before the assert).
- deliberate: Windows range literals 0 and 1 stay literals beside the shared `TOKEN_OFFSET_HIGH`.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=e0aa3e8859e0 -->
