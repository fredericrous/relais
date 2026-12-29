---
status: done
branch: prog/relais-modularise/deep-prism-find-what-writes-greenlift-state-before-the-migr
repos: [relais]
adrs: []
ticket: relais:relais-modularise/deep-prism-find-what-writes-greenlift-state-before-the-migr
plan-id: p-01MB0DKK3HQA391XBMZSN0GAW8
---
# migrate sets aside stray greenlift state

## Review panel

👉 **Decide:** none — a programme ticket; the map's approval covers it.
**Changed by review:** set aside before the journal entry; numbered aside; a held lock is not scratch.
📍 relais · 2 phases · 693 words · next: Phase 1. Panel: backend, lang:rust, tui, unix.
**Verdicts:** 3 approve-with-changes, 1 approve; 1 carried; words 566 → 693 (×1.22).

## Picture

```
greenlift state before migrate      the state-dir step
  absent                       -->  moves relais there (today)
  empty drive/*.lock and a     -->  renames it greenlift.before-migrate,
  ledger with no rows               then moves relais there (new)
  anything else                -->  refuses, as today
```

What the greenlift state directory holds decides what the step does.

## Goal

On this machine `~/.local/state/greenlift` exists before any `greenlift
migrate`, and `migrate` refuses because of it. The writers are named in the
ticket's Resolution: a starry-garden ticket session ran a binary built in its
worktree, `target/debug/greenlift programme drive --all --dry-run` (the 33
lock files, 2026-12-26 20:00:53Z) and `target/debug/greenlift doctor` (the
ledger, schema applied 21:40:06Z). Any binary built from the tree resolves
`~/.local/state/greenlift` by default (`greenlift-core/src/paths.rs`), so
another verification run will write it again before the switch. The fix is in
`migrate`, not in every writer: when the directory holds only what such a run
leaves, `migrate` sets it aside and goes on; anything else still refuses.

## Non-goals

- No guard that stops a greenlift binary from writing its own state before the
  migration: every command resolves the state directory, and an agent
  verifying a worktree build needs it to work.
- The directory on this machine is not moved or deleted by this ticket: the
  raw-fabric runbook runs `greenlift migrate`, which then sets it aside.

## Phases

- [x] Phase 1 — the set-aside: `crates/greenlift/src/migrate/stray.rs` (new),
  `crates/greenlift/src/migrate/plan.rs`, `crates/greenlift/src/migrate/mod.rs`,
  `crates/greenlift/src/migrate/leftovers.rs`,
  `crates/greenlift/src/migrate/revert.rs`, `README.md`,
  `crates/greenlift-ledger/src/lib.rs`,
  `crates/greenlift/src/migrate/tests.rs`
- [x] Phase 2 — the ticket's Resolution, closed:
  `docs/programmes/relais-modularise/deep-prism-find-what-writes-greenlift-state-before-the-migr.md`

## Behaviour

1. New `migrate/stray.rs` with `is_scratch(dir) -> bool`. It is true only when
   `dir` is a real directory whose entries are:
   - `drive/`, a real directory holding only empty regular `*.lock` files;
   - `ledger.sqlite`, and its `-wal`, `-shm` or `-journal` side files, where a new
     `greenlift-ledger` function (any schema version, read-only, with a busy
     timeout) finds no row in any table except `schema_migrations` and
     `sqlite_sequence`.
   Anything else, an unreadable entry, or a ledger that does not open makes it
   false. A lock that `LockFile::try_acquire` finds held also makes it false (a
   run is still at work there); a test holds one and expects a refusal.
   `aside(new)` is the first free sibling `<name>.before-migrate[-n]`, chosen
   as `leftovers::aside` chooses its name.
2. `plan::plan_dir`: for `Step::StateDir` only, a `new` that `is_scratch` is
   not in the way.
3. `mod.rs` `migrate`, for `Step::StateDir`, before `intend` journals it: when
   `old` is a real directory and `new` is scratch, rename `new` to its aside;
   then `intend` and `apply` as today. The check runs again at that point, the
   aside is chosen then (by `symlink_metadata`: `rename` replaces an empty
   directory), and a failed rename leaves no journal entry. A rerun after a crash between the two finds `new`
   gone and only moves. `--revert` moves the state back and leaves the aside.
4. Whether the set-aside applies is decided before `intend` (afterwards `new`
   is relais's state). The dry run and the apply each print it as its own
   line: `would set aside <new> to <aside>` / `set aside <new> to <aside>`,
   followed by `(only what a greenlift run made before the migration)`. Tests
   assert both.
5. `leftovers::not_ready`: a scratch state directory beside relais's is not
   "move that aside first"; it lists the old directory as not migrated, as
   when `new` is absent.

## Verification

Tests in `migrate/tests.rs`:
- a greenlift state directory with `drive/x-p.lock` (empty) and a ledger made by
  `greenlift_ledger::Ledger::open` migrates: the dry run names the set-aside,
  the apply leaves relais's state at `new`, the stray one at the aside, and
  `--revert` puts relais's back and keeps the aside;
- one whose lock file holds bytes, or whose ledger has a row in any table but
  the schema's, is still
  refused (the existing `hook_journal.jsonl` test stays);
- a scratch directory whose `.before-migrate` is taken goes to
  `.before-migrate-2`;
- `not_ready` on a scratch directory does not say "move that aside first";
- with the stray directory already at the aside and no journal entry (a crash
  after the set-aside), a rerun migrates.

Then `make check` in the worktree.

## Code review

- relais: backend, lang:rust, unix (tui left out: two output lines, no layout; architect left out: one module inside `migrate`, no new seam)

## Implementation review

implementation-review, backend, lang:rust, unix (sonnet), two rounds. Fixed and tested: `doctor` reports a held lock as a wait, not "move that aside first"; the recheck before the journal names a held lock, and fails on spoiled content with nothing renamed or journalled; a `-journal` side file is scratch; `--revert` of an unfinished step beside a stray state refuses with "run `greenlift migrate` to finish the step" instead of the `ln -s` advice, and no longer asks to stop an orchestrator in the stray directory; a held one waits for its run, naming the revert to retry; a revert stopped after its move back says to move the stray aside. Fixed without a test: a failed set-aside prints no `--revert state-dir` hint; the rename error names both paths; the ledger function documents the checkpoint on close. Left (low): a busy or unreadable stray ledger refuses as "move it aside" without naming the cause.

## Full reviews (reference)

Round 1 (sonnet):
- backend: approve-with-changes (59k, 52 s). #1 blocking: a crash between `intend` and the rename dead-ends (resolved by lang:rust#1); #2 high: the apply line is built after apply (resolved by tui#2); #3 medium: number the aside (applied).
- lang:rust: approve-with-changes (69k, 78 s). #1 high: set aside before `intend` (applied); #2 medium: the row check belongs in `greenlift-ledger` (applied); #3 medium: more tests (applied, the taken-aside case numbered).
- tui: approve-with-changes (42k, 29 s). #1 high: duplicate of lang:rust#1; #2 high: its own line, decided before acting (applied); #3 rejected: moot once the aside is numbered; #4 rejected: the aside is not journalled.
- unix: approve-with-changes (55k, 56 s). #1, #2 duplicates; #3 medium: a held lock is not scratch (applied); #4 low: recheck the aside with `symlink_metadata` (applied).

Round 2 (sonnet, delta):
- backend: approve (67k, 16 s).
- lang:rust: approve-with-changes (73k, 19 s). New medium, carried into implementation: a read-only open of a WAL ledger without `-shm` fails, so open the original read-write without `CREATE` and with `PRAGMA query_only`, not a copy.
- tui: approve-with-changes (45k, 19 s). Carried into implementation: an unfinished state-dir step whose `new` is scratch again after `intend` is not `both_directories`; a held lock gets its own refusal ("a greenlift run still holds <lock>: let it end").
- unix: approve-with-changes (61k, 20 s). Carried into implementation: when the recheck finds `new` no longer scratch, the step fails before `intend`, with no journal entry.

codex: not run (ticket session).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=4d5671555244 -->
