---
status: active
branch: prog/fleet-orchestrator/elite-wizard-a-drive-round-takes-under-120-s
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/elite-wizard-a-drive-round-takes-under-120-s
plan-id: p-01MAW24S9TYM393SXPV9XV0F6G
---
# A drive round takes under two minutes

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 4 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** a signal-cut read is never cached; the wait never spins; further cuts need a reviewed amendment.
**Verdicts:** 4 approve-with-changes, then 2 approve and 2 approve-with-changes, final backend approve; 1 carried; words 907 → 1197 (×1.32: every addition fixes a finding, none is a phase); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-27-drive-round-under-two-minutes.reviews.md)

## Picture

```
now     one round, 215 s, one child at a time
        main CI through gh   69 s   read again for every map
        git reads            73 s   same default branch, same common dir
        reap: git, lsof, du  37 s
        capacity children    13 s   one per map with ready tickets
        rest                 23 s
        (each child's exit is noticed by a poll of 1 to 20 ms)

after   main CI              read once per repository, several at once
        git reads            default branch in one call; common dir and
                             hold days remembered for the round
        git, capacity        exit noticed when output closes (not gh)
```

Where a round's time goes (measured 2026-12-27), and what each cut changes.
Expected: main CI 69 s to under 10 s (28 distinct calls of about 0.8 s, several
at once); the poll's lag about 20 s less (8 ms on each of 2700 children); git
reads 15 s less. That is about 121 s, over Phase 4's 100 s mark, so one more
cut is likely; it comes as an amendment.

## Goal

A drive round over every map takes under 120 s, so a free place is filled
within about two minutes of a ticket being ready. Measured on 2026-12-27 at
main 6b47f8bf72, release binary, `drive --all --dry-run --no-fetch` on a copy
of the state directory: 225 s at load 24 (mean), 215 s at load 12.

The profile (stack samples of the whole round, and a timing shim on each
child): 76 `gh api` calls take 58 s though only 28 are distinct; 3452 children
in all; the main thread sleeps in a poll loop 81 % of the time.

## Non-goals

- Passes in parallel: each holds its programme's lock and the walk is one.
- The reap step's own `git`, `lsof` and size walks, and `capacity` as a child:
  left as they are, and named with their times in the Resolution.
- What a round decides, prints or writes, the drive lock, the judgement caps,
  the spend ceiling, and the ordering's deadline (starry-garden).

## Code review

- relais: backend, lang:rust, unix (tui left out: no line a person reads changes)

## Behaviour

- **Main CI once per round.** `GhMainCi` remembers each repository's verdict in
  memory until `CACHE_TTL` (5 min) after it was read from `gh`: a file-cache
  hit keeps its file's `read_at_secs`, so the bound never grows. A dry run, which
  writes no cache file, then asks `gh` once per repository instead of once per
  map. A read cut by a signal is neither remembered nor written to its cache
  file (today it is stored as `Unknown` for 5 min, which holds nothing back),
  and no further read starts once a signal is pending. A repository that git
  cannot name is not remembered either.
- **Main CI of several repositories at once.** Before the passes, when the
  guard is on, the repositories that hold a map with a ready ticket are read
  on at most 8 threads; and each pass reads the repositories its ready tickets
  touch the same way. Two directories of one repository are asked once. The
  guard's loop, its order, its markers and its lines do not change: it reads
  the remembered verdicts.
- **A child's end is noticed at once.** `run_with_timeout` and
  `run_session_with_timeout` wait on a wake channel of the reader threads (each
  `done` result stays for `collect`), for at most the current tick, so wall
  and cancel are checked as often as today. When both pipes reach their end the
  child is checked at once, then the loop sleeps from 1 ms, doubling, and never
  spins. `wait_for_exit`, which has no pipes, and `gh`, which has its own 20 ms
  poll (`ci_gh.rs`), are unchanged.
- **The default branch in one git call.** `origin_default` asks one
  `for-each-ref` for `origin/HEAD` and `origin/main` instead of a
  `symbolic-ref` and one or two `rev-parse`. A dangling `origin/HEAD`, or one
  that is no symbolic ref, still falls back to `origin/main`; git out of file
  descriptors, out of time or interrupted is still an error. Refnames are matched
  exactly; when the call fails for another reason (a ref naming a missing
  object), the reads of today are made instead.
- **What cannot change in a round is asked once.** The gate remembers a
  directory's git common directory, answered only while the directory exists, in
  a map of its own that `Gate::budgeted` shares by `Arc`;
  `hold_day` reads through the object memo when the programme was read at a
  commit id. Refs, `status` and `HEAD` are asked every time, as today.

## Phases

- [ ] Phase 1 — main CI remembered and read several at once:
  `crates/greenlift/src/cli/programme/drive/main_red.rs`,
  `crates/greenlift/src/cli/programme/drive/main_red/guard.rs`,
  `crates/greenlift/src/cli/programme/drive/eligible.rs`,
  `crates/greenlift/src/cli/programme/drive/tick.rs`,
  `crates/greenlift-programme/src/programme/main_ci.rs`
- [ ] Phase 2 — a child's end wakes its waiter:
  `crates/greenlift-core/src/procs.rs`
- [ ] Phase 3 — fewer git reads:
  `crates/greenlift-programme/src/programme/load/source.rs`,
  `crates/greenlift-programme/src/programme/load/git.rs`,
  `crates/greenlift-programme/src/programme/load.rs`,
  `crates/greenlift-programme/src/programme/gitgate.rs`
- [ ] Phase 4 — measure, release note and Resolution:
  `changes/drive-round-under-two-minutes.md`,
  `docs/programmes/fleet-orchestrator/elite-wizard-a-drive-round-takes-under-120-s.md`.
  Above 100 s (a margin for load), this plan is amended and reviewed again
  before any further cut, each with its Behaviour line, its files and a test.
  Candidates, in this order: the ordering reads repositories several at once
  (`eligible.rs`; how the ordering's wall is shared must be stated); the
  capacity children of one priority run at once
  (`crates/greenlift/src/cli/programme/drive/queue.rs`; the seats must still be
  listed once, and ticket maps answered before standing ones).

## Decision log

- 2026-12-27 — the verdict memory keeps the file cache's 5 min, because a round
  on a loaded host can outlast it and a live pass re-reads then.
- 2026-12-27 — a live round already shares verdicts through the cache files, so
  it gains from the reads at once, not from the memory; the dry-run figure
  overstates the live gain there, and the Resolution says so. A live round needs
  the release: its time is read from `pass.log` after it, a dated ticket the
  fold files.

## Verification

- Phase 1: unit tests with a counting `gh` shim: two passes on one repository
  ask once on a dry run; an interrupted read is asked again and leaves the
  cache file byte-identical; a file hit expires at its file's own time; two
  repositories are in flight together → (pending)
- Phase 2: the poll's first tick and cap are parameters of the wait; with both
  at 30 s a child that exits after 10 ms returns in under 10 s; one that closes
  its pipes and sleeps is killed at the wall after a bounded number of polls;
  and the existing `procs` tests → (pending)
- Phase 3: `Gate::spawned` counts: one call for the default branch, one for a
  common directory asked through a gate and its budgeted gate, one for a hold day asked twice; dangling,
  absent and non-symbolic `origin/HEAD`, and a ref naming a missing object → (pending)
- Phase 4: the round, before and after back to back on one copy of the state
  directory with release binaries, its `orchestrator/main-ci` emptied before
  each run, load stated: under 120 s, the same stdout and stderr lines in the
  same order but for ids and times, the profile outside git, and the time to the first
  pass line → (pending)

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=ce7b94371ecc -->
