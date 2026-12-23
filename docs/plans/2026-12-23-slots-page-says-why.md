---
status: done
plan-id: p-01MAG6VFYP7QHWXX0NDQQ99T12
branch: prog/follow-ups/mobile-comet-slots-page-says-why
repos: [relais]
adrs: []
ticket: relais:follow-ups/mobile-comet
---
# relais slots: say what runs, why the free slots stay shut, and what runs outside

## Review panel

👉 **Decide:** none — approve if a relais-only page change (no greengate API or crate bump) is what you want.
📍 relais · 1 PR · next: worktree, then Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** reason and outside rows moved above the bar; held slots from the lock-confirmed status with lease weight; `ps` scan off-thread with a deadline.
📄 Full reviews: [2026-12-23-slots-page-says-why.reviews.md](2026-12-23-slots-page-says-why.reviews.md)
**Verdicts:** 5 approve-with-changes; 10 carried (the Picture still draws the old row order: the target frame wins); words 960 → 1280 (×1.33, Codex highs exempt); remove 0, merge 0.

## Picture

```
 today                              after this plan
 -----                              ---------------
 host slots  cap 3                  host slots  1 of 3 running
 [#] [ ] [ ]                          · 2 free, shut: load 490 >= 14
   relais-wt-f565 · probe · 49m     [#] [ ] [ ]
   #1 ... (17 lines)                running
                                      relais-wt-f565 · probe · 8s
                                        · waited 49m
                                    waiting (17)
                                    outside slots: 7 cargo commands
```

A reader of the slots page used to guess why two slots sat empty; after
this plan the page states the load test that keeps them shut and counts
the cargo work that runs outside the slots.

## Context

The person read `relais slots` at load 490 and saw `[#] [ ] [ ]` above 17
numbered lines. They took it for "one slot used, page wrong", and could not
tell what the slot was running. All of it was true, and none of it was said:

- The holder row carries no label. Its age (`49m`) counts from when the job
  *joined the queue* (`Holder.started_ms`); it had held the slot for seconds.
- The two empty boxes were free but shut: under automatic sizing, a second
  holder is admitted only while `load1 < cores + 4 × holder jobs`
  (`greenharness_slots::load_limit`), here 490 against 14. The page never
  says so, so "2 free" reads as "2 idle".
- Most of the host's load was cargo run directly by agent sessions, outside any
  slot. The page cannot show that today.

Outcome: one glance answers "how many run, what, since when, why the others
wait, and what loads the host besides".

## Target frame (once, 80x24, today's state)

```
relais slots  updated 01:53:46
host slots  1 of 3 running
  2 free, shut: load 490 >= 14
  outside slots: 7 cargo commands
[#] [ ] [ ]
running
  relais-wt-f565 · pre-push-greenspotter-cli-probe · 8s · waited 49m
waiting (17)
  #1 relais-wt-ticket-ids · pre-push-greenspotter-cli-probe · 46m
  …
[#] busy  [ ] free  #n waiting  #- gone
```

The reason and `outside slots` rows sit above the bar, so `+N more` never
drops them; both are drawn on an idle pool too. Each fits 40 columns; the
limit's arithmetic (cores + 4 × jobs) goes in `docs/cli.md`, not the row.
New text is ASCII (` - `, `>=`) under `--ascii`.

Status variants (first match wins; all but the title go on the reason row):
- incomplete read (`Unrecorded::Unknown`, admission lock busy) → title
  `cap 3 · state unknown (read incomplete)`, no reason row, no outside row
- no free slot → `3 of 3 running`
- `Sizing::Fixed` → `2 free`
- no slot held (records and unrecorded) → `3 free` (the floor admits the head)
- load known and `>= limit` → `2 free, shut: load L >= N`
- admitted under 60 s ago (`admitted-at`) → `2 free, ramp Ns` (pool-wide;
  a sibling of a holder skips it, a heavier head may still wait: the page
  never promises when a waiter runs, and `docs/cli.md` says so)
- otherwise → `2 free`

## Decisions

- **Holder age** = time since the grant: the mtime of its
  `holders/slot-N.who` record (written at grant, rewritten by `Lease::rename`,
  which also resets `started_ms`). Matched to a `Holder` by `pid` and
  `started_ms` read from the record JSON (serde_json; `Holder::from_json` is
  private in the pinned 6.13). `waited` = grant − `started_ms`, shown only
  when ≥ 1 s. No matching record → the old single age, unlabelled.
- **Shut reason**: a pure function in `mod.rs` (sizing, held slots, cap,
  load, cores, jobs, `admitted-at`, now) mirroring `Waiter::poll_with` from
  public 6.13 items (`load1`, `load_limit`, `parallelism`, `Machine.cores`).
  Occupancy is the lock-confirmed `Status` (its holders are read only for
  slots whose lock is held; a busy lock gives the unknown variant), never a
  live-pid scan of records. A holder's weight is the number of `slot-N.who`
  records matching it by `pid`, `started_ms` and lease id (at least 1), so a
  weight-2 lease counts two slots; held = that sum + `Status.unrecorded`.
  The two reads are not one snapshot: a release between them skews one
  frame, which the 1 s refresh corrects. No crate bump. Jobs count once per record `lease` id; an absent `jobs`, and each
  held slot with no record, adds `parallelism(1, cores, cap)`, as the crate
  does. Unreadable load → no reason. A reading, not a verdict: "shut", not
  "refused".
- **Outside slots**: `ps -ww -Ao pid=,ppid=,comm=` (two numeric fields, the
  rest of the line is `comm`, spaces included; a non-zero exit is a failure).
  Count rows whose `comm` basename is `cargo` with no `cargo` ancestor (a
  nested cargo counts once) and no holder-`pid` ancestor; the walk visits
  each pid once (reused pids can form a cycle). The scan runs on a
  background thread with a 1 s deadline (killed and reaped past it), at most
  every 5 s; the cache holds the process table, and the count is recomputed
  against each read's holder pids. The line is left out, never `0`, when `ps`
  fails or times out, a held slot has no record, or the read is incomplete.
  Unix only. The view gets a plain `Option<usize>`.
- **Rows**: paths shown by their last component when a row does not fit, then
  `waited` drops, and only then is the command cut; `$HOME` shown as `~`
  otherwise. MIN_WIDTH stays 40.
- **Section labels** `running` / `waiting (N)` appear only with rows. The
  legend says `[#] busy` (fits 40 columns).

## Phases

### Phase 1: one PR

Files: `crates/relais/src/cli/slots/mod.rs`, `crates/relais/src/cli/slots/view.rs`, `crates/relais/src/cli/slots/live.rs`, `crates/relais/src/cli/slots/outside.rs` (new), `crates/relais/tests/slots_once.rs`, `features/watch-host-slots.md`, `docs/cli.md`, `changes/slots-page-says-why.md` (new)

- `mod.rs`: `read_pool` adds `granted_ms` per holder and the admission
  reading (the pure function above); `outside.rs` holds the `ps` scan and
  its pure parse/count.
- `view.rs`: `HolderView.granted_ms: Option<u128>`, `PoolView.admission`,
  `Context.outside: Option<usize>`, the reason and outside rows, section
  labels, legend, row shortening.
- `live.rs`: the background scan and its 5 s cache; scan and clock injected.
- `slots_once.rs`: expectations for the new rows.
- `features/watch-host-slots.md` gains the rules (the page says why free
  slots are shut; it counts cargo outside slots); `docs/cli.md`; a
  `changes/` fragment, not `CHANGELOG.md`.

## Verification

- Unit tests for the admission function: load equal to the limit is shut,
  unreadable load gives no reason, Fixed never shuts, ramp under and at 60 s,
  unrecorded slots add jobs and count as held, a weight-2 lease counts two
  slots and its jobs once; checked against `Waiter::poll_with` with a fixed
  `Probe` on a scratch dir.
- Unit tests in `view.rs` for each status variant, the running/waited
  suffix, the missing-record fallback, row shortening, `outside` none/some,
  80x24 with 17 waiters (reason and outside rows visible), and 40 columns.
- Unit tests for the `ps` parse and count (nested cargo, cargo under a
  holder, orphan ppid, a `comm` with spaces, a ppid cycle) on fixed text, and
  for the live cache with a failed and a hanging scan (keys still answered).
- `crates/relais/tests/slots_once.rs`: a real lease (its `started_ms`
  backdated 5 s) plus a queued ticket → `running`, `waiting (1)` and a
  ` - waited` suffix (the harness runs `--ascii`).
- `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test -p relais
  --bins -- slots`; `cargo test -p relais --test slots_once`.
- Real host: `relais slots --once` shows the shut reason and the outside
  count; compare it with a `ps -ww -Ao pid=,ppid=,comm=` listing taken at the
  same moment, counting each outermost `cargo` once and dropping holder
  descendants.

## Non-goals

- No change to admission itself (greengate's plan
  `2026-12-09-host-slots-light-lane.md` owns that).
- Not moving direct agent `cargo test` runs under slots; that is a separate
  question (a follow-up ticket if the person wants it).
- No `--json`.

## Code review

- relais: backend, lang:rust, unix, tui

## Outcome

Phase 1 is implemented in this branch. Observed before the push, on macOS:

| Check | Expected | Actual |
| --- | --- | --- |
| slots unit tests (admission, view, `ps` parse, live cache) | pass | 81 passed, 0 failed; repeated 40 times, 0 failed |
| `crates/relais/tests/slots_once.rs` | pass | 4 passed; repeated 10 times, 0 failed |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 | exit 0, before the last edit (scan deadline, comments, docs) |
| `make lint-windows` | exit 0 | exit 0, before the same edit |
| real host, `relais slots --once`, load 430 | shut reason and outside count | `2 free, shut: load 430 >= 14`; outside row missing: `ps` took 1.13 to 1.95 s, over the 1 s limit |
| the same with a 4 s limit, load about 530, 25 runs | both rows | 20 with the row, 1 past the limit, 4 `state unknown` (admission lock busy) |
| page count beside an independent `ps` count, load about 950, 4 runs | equal | 3 runs: page 1, `ps` 1 (of 2 cargo in all); 1 run without the row |
| live page on a pty, `q` and Ctrl-C | clean exit | exit 0 and 130, terminal restored |
| `relais slots --once \| head -1` | quiet end | one line, no panic |

Only the 4 s and page-count rows were run after the scan-deadline edit; the
tests, the lints, the pty and the `head` checks came before it. CI runs the
tests and lints on the pushed tree.

## Decision log

- The relais run of this contract ended `budget_exhausted` while queued for a
  host slot; its preserved patch was applied and finished by hand.
- Scan limit 4 s, not 1 s: at 1 s the row vanished under load, when it
  matters. `--once` can wait that long; the live page scans in the background.
- Wording, from the code review: `ramp: last start Ns ago` (`ramp Ns` read as
  a countdown), `state unknown` without `(read incomplete)` (cut at 40
  columns), `N busy, details unknown`, and `queue (none waiting)` over gone
  jobs only.
- The outside row is also left out while the last read is stale: a fresh
  process table cannot be judged against old holders.
- `state unknown` shows for one refresh when a waiter holds the admission
  lock, about 1 read in 6 with 17 waiting: a follow-up, in the inbox.

## Implementation review

- implementation-review (opus): approve-with-changes twice; code findings fixed, the plan-only ones by this commit. 119k, 70 s; delta 52k, 229 s.
- backend: approve-with-changes, 5 fixed; delta approve. 87k, 95 s; 40k, 162 s.
- lang:rust: approve-with-changes, Windows dead code fixed; deliberate: hand-read record tolerates a bad optional field; delta approve. 74k, 59 s; 35k, 160 s.
- unix: approve twice. 61k, 57 s; 30k, 179 s.
- tui: approve-with-changes, 4 fixed; delta approve. 63k, 44 s; 28k, 125 s.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=3c87a2c2d049 -->
