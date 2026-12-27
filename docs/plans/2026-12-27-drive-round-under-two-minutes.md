---
status: done
branch: prog/fleet-orchestrator/elite-wizard-a-drive-round-takes-under-120-s
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/elite-wizard-a-drive-round-takes-under-120-s
plan-id: p-01MAW24S9TYM393SXPV9XV0F6G
---
# A drive round takes under two minutes

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 7 phases · next: none, all done. Panel: backend, lang:rust, tui, unix (sonnet), then again on the amendment.
**Changed by review:** cut reads are never cached; budgeted gates share permits but keep their own clock; a disputed free-place count is asked again alone.
**Verdicts:** first body approved; each amendment: 4 approve-with-changes, then approvals, backend last with low findings carried; 7 carried, 3 rejected; words 907 → 2500 (three phases added, each after a measure over the target).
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
        ordering             up to 8 repositories side by side
        capacity children    up to 4 at once, ticket maps first
        repository name      asked once per directory
        workflow jobs, origins, map place   read together
```

Where a round's time goes (measured 2026-12-27), and what each cut changes.
Expected: main CI 69 s to under 10 s (28 distinct calls of about 0.8 s, several
at once); the poll's lag about 20 s less (8 ms on each of 2700 children); git
reads 15 s less. Measured after those cuts: 131 s at load 7, so the last two
lines were added by amendment.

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
- **The ordering reads repositories side by side** (amendment). `eligible`
  reads up to 8 repositories at once, handed out in path order; one thread does
  all of a repository's reads, in today's order. Its budget is set when its
  first read starts, by today's rule: a third of the round's wall or what is
  left of it, whichever is smaller. As today the budget counts git's busy time,
  so a started repository can end after the wall by the time it spent outside
  git. Once the wall is spent no repository is started, and the `never read`
  line counts those not started. Stale `waits_on` answers are refreshed by one
  thread at a time, the source and the answers behind one lock
  (`dyn ReleaseSource + Send`), so two maps that wait on one release ask it
  once; time in which a refresh runs, one still running included, stays out of
  the wall. Everything found (targets, problems, cuts, skipped, awaited and ready
  repositories, stderr lines) is collected per repository and said in path order
  once the threads are joined, so output never depends on which read ended
  first. A signal starts no further repository, and what was collected by then
  is still said.
- **Budgeted gates share the open files** (amendment). Today a budgeted gate has
  permits of its own, so 8 could start 8 times the gits the limit allows.
  `Gate::budgeted` now shares the permits (the running and draining counts and
  their condvar) with the gate it is made from; busy time and the cut stay per
  gate, and each gate also counts its own running processes, which alone starts
  and stops its busy clock. One repository alone can still use the whole limit, and the retry after
  too many open files still runs alone.
- **Capacity children of one priority run at once** (amendment).
  `Greenlift::probe_all` runs several probes and gives their answers in the
  asked order: the default is one after another, the real one runs at most 4 at
  once, each with today's wall and cancel. `ask_maps` still asks every ticket
  map before any standing one. The seats are still listed once: in each
  priority the maps that want a seat are asked one at a time until one answers
  (with or without seats: none are listed when `cluster_seats` is unset), then
  the others together, with `--no-cluster`. A child that finds the slot admission
  lock busy counts holders without probing them, which can only report too few
  free places; so when the answers disagree on `free`, one map is asked again
  alone, without `--ready`, and its host count is the one used. A map not yet
  asked when a signal comes is not started; its answer is an
  `ErrorKind::Interrupted` error, so its line halts as interrupted.
- **A repository's name is asked once a round** (amendment). `GhMainCi`
  remembers the GitHub name and default branch it read for a directory; an
  error is never remembered. It lives for one command, so a changed remote is
  read by the next tick.
- **What cannot change in a round is asked once.** The gate remembers a
  directory's git common directory, answered only while the directory exists, in
  a map of its own that `Gate::budgeted` shares by `Arc`;
  `hold_day` reads through the object memo when the programme was read at a
  commit id. Refs, `status` and `HEAD` are asked every time, as today.
- **Independent reads run together** (second amendment).
  - (a) The jobs of a repository's judged workflow runs are read several at once
    through a batch method of `CiSource` (serial by default; `GhCiSource`
    threads it, so the trait needs no `Sync`), then the older runs that red
    workflows ask for. The verdict is judged from the same runs in the same
    order. The error kept is the one the serial read would have met first, by
    workflow then run: after a failed judged read, the red workflows that sort
    before it are still walked back, and their error wins. A read not started is
    an error, never a missing run. At most 16 `gh` run at once in a drive, over
    every repository; the signal is looked at again once a slot is held, before
    the spawn, and the slot is given back on every return.
  - (b) `read_origins` asks the checkouts' `origin` on 8 threads through the same
    gate. Names, unread lines and the first error keep path order, and after an
    error no further checkout is taken.
  - (c) `resolve` reads origin's view and the checkout's state together. The
    state's `status` then `HEAD` stay one after the other, so a commit made
    between them is seen by one of the two. Origin's error is said before the
    checkout's, as today.
  - `par_map` starts its threads as named workers (`spawn_worker`), so a panic
    there is silenced as elsewhere. No read is left out or remembered longer.

## Phases

- [x] Phase 1 — main CI remembered and read several at once:
  `crates/greenlift/src/cli/programme/drive/main_red.rs`,
  `crates/greenlift/src/cli/programme/drive/main_red/guard.rs`,
  `crates/greenlift/src/cli/programme/drive/eligible.rs`,
  `crates/greenlift/src/cli/programme/drive/tick.rs`,
  `crates/greenlift-programme/src/programme/main_ci.rs`
- [x] Phase 2 — a child's end wakes its waiter:
  `crates/greenlift-core/src/procs.rs`
- [x] Phase 3 — fewer git reads:
  `crates/greenlift-programme/src/programme/load/source.rs`,
  `crates/greenlift-programme/src/programme/load/git.rs`,
  `crates/greenlift-programme/src/programme/load.rs`,
  `crates/greenlift-programme/src/programme/gitgate.rs`
- [x] Phase 4 — the ordering reads repositories side by side (amendment):
  `crates/greenlift/src/cli/programme/drive/eligible.rs`,
  `crates/greenlift-programme/src/programme/gitgate.rs`,
  `crates/greenlift-programme/src/programme/par.rs`
- [x] Phase 5 — capacity children at once, a repository's name once (amendment):
  `crates/greenlift/src/cli/programme/drive.rs`,
  `crates/greenlift/src/cli/programme/drive/queue.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`,
  `crates/greenlift/src/cli/programme/drive/steps.rs`,
  `crates/greenlift/src/cli/programme/drive/main_red.rs`
- [x] Phase 6 — independent reads together (second amendment):
  `crates/greenlift-programme/src/programme/main_ci.rs`,
  `crates/greenlift/src/cli/programme/ci_gh.rs`,
  `crates/greenlift/src/cli/programme/drive/main_red.rs`,
  `crates/greenlift-programme/src/programme/load/origins.rs`,
  `crates/greenlift-programme/src/programme/load.rs`,
  `crates/greenlift-programme/src/programme/load/git.rs`,
  `crates/greenlift-programme/src/programme/gitgate.rs`,
  `crates/greenlift-programme/src/programme/par.rs`; the `holds-until` note on
  serial origin reads goes, and the tests' out-of-files switch moves from a
  thread-local to the `Gate`, where worker threads see it
- [x] Phase 7 — measure, release note and Resolution:
  `changes/drive-round-under-two-minutes.md`,
  `docs/programmes/fleet-orchestrator/elite-wizard-a-drive-round-takes-under-120-s.md`

## Decision log

- 2026-12-27 — the verdict memory keeps the file cache's 5 min, because a round
  on a loaded host can outlast it and a live pass re-reads then.
- 2026-12-27 — a live round already shares verdicts through the cache files, so
  it gains from the reads at once, not from the memory; the dry-run figure
  overstates the live gain there, and the Resolution says so. A live round needs
  the release: its time is read from `pass.log` after it, a dated ticket the
  fold files.
- 2026-12-27 — amended after Phases 1 to 3 were measured, back to back on one
  state copy: 375 s before (load 10.0 mean), 174 s after (load 9.4); with the
  timing shim, 131 s at load 7.0. Of those 131 s: ordering 34 s, one repository
  after another; capacity children 16 s, 16 of about 1 s; main CI 14 s, every
  call now distinct; 233 calls ask a repository's name again, about 5 s.
  Expected after the amendment: about 90 s at load 7.
- 2026-12-27 — amended again after Phases 4 and 5: 122 s at load 9.6 (375 s
  before). The ordering fell to 11 s and the capacity children to 8 s; the passes
  are about 95 s, of which `gh` 14 s in series inside each repository, 154 origin
  reads 6 s, and `status`, `HEAD` and origin's ref one by one at each load.
  Expected: about 103 s at load 10.
- 2026-12-27 — 4 capacity children at once, not 8: each is a whole greenlift that
  reads its map with its own gate, and the round runs while tickets build. A
  second signal of the same kind kills the drive and can leave up to 4 read
  probes running (1 today), and up to 16 `gh` reads with no timeout left to end
  them; accepted, as they write only by rename or not at all.

- 2026-12-27 — two end-to-end tests stated the serial order and changed with it: a
  spent wall now takes 24 hung repositories, three for each of the 8 threads, to
  leave one unread; and at a SIGTERM during the capacity ask, the second map's
  probe may have started, since both are asked together.
- 2026-12-27 — the test-only spawn probe lives in `gitgate.rs`'s trailing tests
  module, because the module gates read what follows the first test item as tests.

## Verification

- Phase 1: unit tests with a counting `gh` shim: two passes on one repository
  ask once on a dry run; an interrupted read is asked again and leaves the
  cache file byte-identical; a file hit expires at its file's own time; two
  repositories are in flight together → 652 unit tests of the `greenlift` binary pass, `main_red/read_tests.rs` included; `a_round_reads_the_main_ci_of_two_repositories_at_once` passes through the binary
- Phase 2: the poll's first tick and cap are parameters of the wait; with both
  at 30 s a child that exits after 10 ms returns in under 10 s; one that closes
  its pipes and sleeps is killed at the wall after a bounded number of polls;
  and the existing `procs` tests → relais run `run-6639f592a6b6c-16fde` accepted, its suite included
- Phase 3: `Gate::spawned` counts: one call for the default branch, one for a
  common directory asked through a gate and its budgeted gate, one for a hold day asked twice; dangling,
  absent and non-symbolic `origin/HEAD`, and a ref naming a missing object → relais run `run-6639f599d2bf5-40ff` accepted, its suite included
- Phase 4: with a counting reader, two repositories are in flight together; the
  targets, problems and cuts come in path order whichever read ends first; a
  spent wall counts every repository not started; a refresh longer than the
  wall leaves none unstarted; two maps waiting on one release ask it once; a
  signal starts no further repository; 8 budgeted gates never hold more permits
  together than the limit, and a retry on one waits for the others'; a gate's
  busy time stops when its own last process ends while another gate's still
  runs; the
  existing ordering tests → 652 unit tests pass, `eligible/tests.rs` included; `programme_drive` passes, 91 tests
- Phase 5: a fake that records its probes: ticket maps are all answered before
  a standing one is asked, the seats are listed once, answers land on their own
  map, answers that disagree on `free` are settled by one ask made alone; the
  helper behind the real `probe_all`, given plain `Command`s, runs two together
  and never more than 4; after a signal no further probe starts and unasked
  maps read as interrupted; a second ask of a directory's name starts no git,
  one after an error does → 652 unit tests pass, the `queue.rs` and `drive.rs` probes tests included
- Phase 6: with counting shims, two job reads of one repository are in flight
  together, never more than 16 over two repositories, and none starts after a
  signal, one that waited for a slot included; a red run still walks back and
  gives the same verdict and `since`; the first error in run order is kept, an
  earlier workflow's walk-back error over a later workflow's judged one
  included; two origin reads are in flight together, origins and unread lines
  come in path order and the first failing path's error is returned; `resolve`
  has origin's view and `status` in flight together, starts `HEAD` only after
  `status` ends, gives the same choice, and origin's error first → the whole workspace suite on the final tree: 5622 tests pass; 5 Ctrl-C tests failed because the background shell ignored SIGINT, and pass with it restored
- Phase 7: the round, before and after back to back on one copy of the state
  directory with release binaries, its `orchestrator/main-ci` emptied before
  each run, load stated: under 120 s at a mean load of 10 or less (a run above that is
  reported, and repeated for the verdict), the same stdout and stderr lines in the
  same order but for ids and times, the profile outside git, and the time to the first
  pass line → 88 s at a mean load of 8.8 and 83 s at 7.2, against 375 s at 10.0 and 419 s at 15.8 before; 128 stdout lines in the same order, differing only in pids and minutes, and the same stderr; the profile is in the ticket. Lines print once the round ends, so the first pass line comes with the last

## Implementation review

- implementation-review (opus): approve-with-changes, then on the delta the same with one finding left, this closing record. Six findings fixed.
- backend (sonnet): approve-with-changes, then approve; tests added for both reads ahead.
- lang:rust (sonnet): approve-with-changes, then approve; directories asked once.
- unix (sonnet): approve.
- 252k, 141k, 127k and 88k tokens in round 1; 92k, 39k and 42k on the delta.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=4e253c1b7bb2 -->
