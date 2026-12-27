---
status: done
branch: prog/follow-ups/wooden-kite-a-bumped-ticket-lost-a-freed-place-to-a-lower-ti
repos: [relais]
adrs: []
ticket: relais:follow-ups/wooden-kite-a-bumped-ticket-lost-a-freed-place-to-a-lower-ti
plan-id: p-01MATMKGGFPZGYXDD42PPQ6RTJ
---
# One worktree budget per repository and walk

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 1 phase · done. Panel: backend, lang:rust, tui, unix (sonnet), codex (0.169.0).
**Changed by review:** reading chosen by the budgeted key; bump waits judge the ledger; closed-slot tests really close it.
**Verdicts:** 4 approve-with-changes, then backend approve, lang:rust and codex with changes; 8 carried; words 619 → ~850 (×1.37, findings only); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-27-one-budget-per-walk.reviews.md)

## Picture

```
        prepare (map by map)                  walk (all maps)
now   A reads free 49.3 GiB --+     A: allowed 0 -> bumped refused
      B reads free 59.5 GiB --+     B: allowed 2 -> lower tier starts

after A reads free 49.3 GiB --+--> newest reading per repo_key
      B reads free 59.5 GiB --+    ledger[repo_key] {limit, started}
                                   A and B: allowed 2, bumped first
```

Both maps of a repository judge one reading and count in one ledger.

## Goal

A bumped ticket of a repository is never passed over for a lower tier of the
same repository because of the repository's worktree budget.

## Cause (from data)

At 2026-12-26T05:03:16Z and 10:11:59Z, two maps of relais read different
budgets in one walk.

- `in_flight` was 3 for every map. The three launch records charged to
  relais at each time (docile-stork, super-bolt, jaunty-orbit at 05:03;
  docile-stork, homey-quill, good-moon, jaunty-orbit at 10:11, less the one
  ending before) wrote their exit files hours later: none was stale.
- The footprint is one store entry per `repo_key` (9518016716 bytes).
- So only `free` differs. It is read at each map's prepare
  (`prepare.rs`), and maps are prepared one after another, tens of seconds
  apart. `events.jsonl` shows it directly: 04:40:56Z fleet-orchestrator
  `free_bytes` 52981571584, 04:41:01Z follow-ups 56300986368. At 05:03,
  `budget=2` needs at least 59.3 GiB against the 49.3 GiB the other map read.

## Phases

- Phase 1, one reading and one ledger:
  `crates/greenlift/src/cli/programme/drive/queue.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`,
  `crates/greenlift/src/cli/programme/drive/bump_waits.rs`,
  `crates/greenlift/src/cli/programme/drive.rs`,
  `features/work-programme-tickets.md`,
  `changes/one-budget-per-walk.md`.

  `note_walk_end` also hands each pass what the ledger has left for its key,
  and `observe_own_budget` judges by that instead of `own_launched`, so a
  bump refused for the budget is journalled `WorktreeBudget`.

  In `start_in_order`, before `ask_maps`: for each `repo_key`, take the
  newest readable `free` among the walk's passes (passes are in prepare
  order, so the last one). `budget_for` picks the reading by the key it
  budgets, not by the calling pass, so a ticket charged to another
  repository judges the same figure; a key with no map in the walk keeps the
  asking map's reading (no unrelated volume's), and the ledger seeds it once. It was read after every earlier map's prepare,
  reaps included.

  `Walk` keeps one ledger, `repo_key -> Taken { limit, started }`, for the
  map's own charge and for `Charge::Elsewhere` alike. It replaces the
  `elsewhere` map and the own-charge test `own_launched < at_first.allowed`.
  The slot is seeded at the walk's first read of that key; every launched or
  unconfirmed Mac start counts on every key it is charged to; a cluster start
  counts on none.

  A budget refusal is final for the walk: the slot is closed
  (`limit = started`), so a session ending between two candidates (`in_flight`
  falls; `free` is fixed at prepare) cannot let a lower tier of the repository
  start after a higher one was refused. A unit test of the ledger covers it:
  seeded at `allowed` 2 with one start, refused at `allowed` 0, still refused when the next read allows 2. The
  existing re-read (`allowed == 0`) stays, for starts made outside the walk.

  `close_line` records each approved map's demand within what the walk left
  of its repositories, whether or not the map started a ticket.

  Tests in `queue.rs`, two maps of one `repo_key`, a seeded footprint: the
  first map read too little free space and the second enough for one, a
  bumped ticket in the first, a plain one in the second, one free place: the
  bumped ticket starts and both maps log the same `budget=`. The first map
  reads enough and the newest reading holds none: both wait. A budget of one, two free places, a ticket
  in each map: only the first starts, though no launch record was written.
  Also: a budget of one shared by a ticket charged `Elsewhere` to the key and
  the key's own ticket starts only the first; and, with a budget of two, the key's first ticket
  starts, outside launch records then refuse the second, and the third stays
  refused after those records end (another repository's launches write and
  remove them through `FakeHost::after_launch`). A dry-run bump refused by a sibling's
  start is journalled `WorktreeBudget`.

## Non-goals

- The start order, `Room::admits` and the reserve: unchanged.
- jaunty-orbit's journal and reasons for a bump that waits: already merged.
- Logging the budget inputs of uncapped maps: with one reading per walk, the
  maps can no longer disagree.
- A budget shared across two separate drive processes: `starts.lock`
  already serialises walks.

## Code review

- relais: backend, lang:rust (unix, tui left out: no output or command change)

## Verification

| check | expected |
|---|---|
| the new tests | each fails before the change, passes after |
| `cargo test -p greenlift programme::drive` | pass |
| `cargo clippy -p greenlift --all-targets -- -D warnings`, `cargo fmt --check` | clean |
| `greenlift programme drive --all --dry-run` from the built binary | exit 0; a smoke run only (a budget line prints only for a capped map); equal budgets are proven by the first test's `pass.log` `budget=` assertion |

## Outcome

| check | observed |
|---|---|
| 8 new `queue.rs` tests, `share_readings` and the slot close removed | newest reading x2 and closed slot x2 fail |
| same, the ledger's `start` count removed | count-together, charged-elsewhere, dry-run bump and sibling demand fail |
| same, the per-key reading removed from `budget_for` | newest reading x2 and charged-elsewhere fail |
| mixed-charge demand test, started tickets counted again | fails |
| `cargo test -p greenlift programme::drive` | 210 passed |
| clippy `-D warnings`, `cargo fmt --check` | clean |
| built `greenlift programme drive --all --dry-run` | exit 0; no capped map, so equal budget lines not exercised |
| relais run `run-663946b7d7a46-8964` | accepted, full suite |

## Implementation review

- implementation-review (opus): approve-with-changes, three rounds; all fixed but the last, below. Candidates all fine. 67k, 51 s.
- backend (sonnet): approve after fixes; reading-key test, sibling demand, started-ticket demand, `holds-until` note. 26k, 20 s.
- lang:rust (sonnet): approve; field doc, `left` passed to `close_line`, `limit`. 27k, 28 s.
- deliberate (decided-by: agent, ADR-0080): an unconfirmed launch can still count as one of demand until the next pass, as before this branch.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=ac8f7c749df3 -->
