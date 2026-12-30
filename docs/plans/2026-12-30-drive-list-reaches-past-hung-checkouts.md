---
status: done
branch: prog/fleet-orchestrator/chalky-cactus-the-drive-s-repository-list-reaches-checkouts-be
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/chalky-cactus-the-drive-s-repository-list-reaches-checkouts-be
plan-id: p-01MB3X6NFZ9WZKN89JXSH3N8AR
---
# The drive's repository list reaches past hung checkouts

## Review panel
📍 relais · 1 phase · 1 release · 675 words · next: Phase 1. Panel: backend, lang:rust, tui, unix, codex.
**Verdicts:** round 1 four approve-with-changes, round 2 two approve-with-changes and two approve, codex and final backend approve-with-changes; words 528 → 675.
👉 **Decide:** none — a programme ticket, landing on the map's approval.
**Changed by review:** width is the origin ceiling, not a thread per checkout; the ceiling is tested at admission and sizing.
📄 Full reviews: [2026-12-30-drive-list-reaches-past-hung-checkouts.reviews.md](2026-12-30-drive-list-reaches-past-hung-checkouts.reviews.md)

## Picture

```
listing, h1..h9 hung, z1 healthy      origin wall: 30 s busy time, shared
before  8 workers: h1..h8 ########################## 30 s
        h9, z1 ................................... refused, never listed
after   as many threads as the origin ceiling (at most 64)
        h1..h9 ################################### 30 s
        z1     # listed
```

Hung reads stop filling every listing worker, so `z1` is read beside them.

## Goal
One hung `git remote get-url origin` may run for the whole 30 s wall the
pass shares. `Repos::refresh` reads eight at a time, so eight hung
checkouts sorting first use up the wall, and a new checkout after them is
never listed, on any pass. After this change one drive pass lists it.

Reading unlisted checkouts first does not help: a hung checkout never
answers, so it is never listed either. The fix is that a hung read no
longer holds another read back.

## Non-goals
- No change to the wall's value, to the limit of one read, to the printed
  lines or to the fail-closed rule for names.
- No new state: nothing remembers across passes which checkout hung.
- Name resolution (`read_origins`) keeps its eight workers and fail-fast.

## Code review
- relais: backend, lang:rust, unix (tui left out: no command line or output changes)

## Behaviour
- `Repos::refresh` takes a width and reads with a `par_map` of that width;
  the drive passes the gate's origin ceiling, so no thread only waits and
  none is unbounded. The reader's gate still bounds the git processes.
- An origin read waits on the disk, not the CPU, so its permit is bounded
  by descriptors, not cores: the ceiling is `min(64, what the open file
  limit allows)`, or the gate's own limit where that is higher (over 16
  cores). Ordinary git keeps the gate's limit. A two-core host has a gate
  of 8, which eight hung checkouts would fill. The permits
  stay one shared pool; only the ceiling a waiter compares against differs.
  `Gate::for_open_files` computes the ceiling; `Gate::new(limit)` sets it to
  `limit` (tests raise it explicitly), and `Gate::budgeted` copies it.
- So fewer than that many hung checkouts hold nothing back. As many or
  more still do, and that is out of scope. The ceiling is 64 only with
  descriptors to spare: at a soft limit of 256 it is at most 28.
- A hung read is timed out at the wall as before and counted in the drive's
  `origin reads stopped` line, which names the first three of a group and
  then says `and N more`.

## Phases
- [x] Phase 1: `Gate` gets the origin ceiling
  (`crates/greenlift-programme/src/programme/gitgate.rs`);
  `run_git_refusable` takes which ceiling
  (`crates/greenlift-programme/src/programme/load/git.rs`,
  `crates/greenlift-programme/src/programme/load/origins.rs`);
  `par_map` with a width (`crates/greenlift-programme/src/programme/par.rs`,
  `crates/greenlift-programme/src/programme/repos.rs`, with the
  `Repos::refresh` doc comment that states the `PARALLEL` bound); tests
  (`crates/greenlift/tests/programme_drive.rs`); docs
  (`docs/SPEC.md`, `features/work-programme-tickets.md`); release note
  (`changes/drive-list-reaches-past-hung-checkouts.md`); ticket Resolution.

## Verification
- A `drive --all` over nine hung plain checkouts `h1`..`h9` and a healthy
  unlisted `z1` after them lists `z1` and asks each hung one once. Its stderr
  has one `origin reads stopped` line with `timed out: ` ending in
  `and 6 more` and no `not read` group. It fails before the change.
- A read-path unit test: on a gate with core limit 1 and a higher origin
  ceiling, and on a `budgeted` gate made from it, a healthy origin is read
  while another read is still held. It fails if the origin permit compares
  against the core limit.
- A unit test of the ceiling: 64 on two cores with descriptors to spare,
  follows the descriptors below that, and equals the gate's limit on 32
  cores, where the limit is 128.
- `cargo test` of both crates' touched modules and clippy `-D warnings`.

## Decision log
- 2026-12-30: lift the hold a hung read has on the others, not reorder the
  reads; an order cannot tell an unlisted hung checkout from an unlisted
  healthy one. No shorter limit per read: a slow healthy checkout would be
  timed out and its name resolution would fail closed. decided-by: agent
  (ADR-0080).

## Observed
- Listing width forced back to 8: `a_drive_asks_each_hung_plain_checkout_once`
  fails, `h9` is never asked. With the fix it passes: each of `h1`..`h9`
  asked once, `z1` listed, one stop line with `and 6 more` and no `not read`.
- Rebased on main: `cargo test -p greenlift-programme --lib -- gitgate
  origins repos:: reclaim::repository origin_url` → 93 passed;
  `programme_drive -- origin hung_plain` → 8 passed.
- After the review fixes, under `ulimit -n 256`: the `gitgate origins` tests
  (27) and `hung_plain` (1) pass; clippy on both crates, `-D warnings`, clean.

## Implementation review
implementation-review: approve-with-changes, then Delta approve-with-changes; test `expect` fixed, plan results and ticks written here (96k, 68 s; 38k, 29 s).
backend: approve-with-changes, then Delta approve; limit test, module doc, holds-until added (85k, 88 s; 23k, 26 s).
lang:rust: approve-with-changes, then Delta approve; module doc reworded (67k, 30 s; 25k, 20 s).
unix: approve; no findings (44k, 38 s).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=8b1ccc62c44c -->
