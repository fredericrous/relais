---
status: active
branch: prog/follow-ups/eerie-pirate-a-ticket-outside-the-map-s-repository-waits-on-t
repos: [relais]
adrs: []
ticket: relais:follow-ups/eerie-pirate-a-ticket-outside-the-map-s-repository-waits-on-t
plan-id: p-01MATEYS1DFC4QQKG6KH0MBBNN
---
# A ticket outside the map's repository waits on that repository's budget

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 1 PR · next: plan commit, then implementation. Panel: architect, backend, lang:rust, po, tui, unix (sonnet); codex: not run.
**Changed by review:** launch records carry `charged`, so in-flight counts by the ticket's repositories; per-ticket skipped line; demand counts only admitted tickets.
**Verdicts:** round 2: 1 approve, 5 approve-with-changes; 8 carried; words 1056 → 1370 (×1.30, blocking-driven); remove 1 (step 6).

## Picture

```
map relais (budget k: 0)              walk, one Mac start each
  ready own-1   repos absent   --->  Own: map budget k ...... waits (0)
  ready own-2   repos=[relais] --->  Own: map budget k ...... waits (0)
  ready ext-1   repos=[b]      --->  Elsewhere: budget of b . starts (1)
                                       map k not charged: its relais
                                       checkout is ~31 MB, the floor
                                       still guards the disk
```

The picture shows one walk over a map whose own budget is 0: the map's own
tickets wait on it, and the ticket that names only `b` is gated by `b`.

## Goal

The drive's worktree budget (f200) charges a ticket the repositories it
builds in. A ticket whose `repos` leave out the map's own repository is
gated by the budgets of the repositories it names, and the map's
repository is not charged for it. The map's own tickets are gated as today.

The map (`follow-ups`) has no Goal anchor: there is no goal to copy.

## Decision

Per ticket, and the map's footprint is not the right charge for a ticket
that does not name the map's repository.

- A ticket that builds in the map's repository names it: `repos` absent
  means the map's own repository, and a ticket that changes code there lists
  it. A ticket whose `repos` leave it out has, in the map's repository, only
  the checkout the launch makes and its own ticket file edit.
- Measured (`~/.local/state/relais/orchestrator/sweep.log`, 2026-12-26):
  the relais worktrees of the homelab-only tickets of `fleet-orchestrator`
  were 31.1 MB (good-moon), 31.1 MB (tough-jar) and 31.3 MB (elated-bridle).
  The relais footprint charged them is 8.94 GiB, the largest of the last 5
  relais measures, all from tickets that build relais (`target/`).
  31 MB is 0.3% of it, under the floor's 15 GiB margin, so it gets no charge
  of its own. The disk floor still stops every start, theirs included.
- f200's question 1 asked for a cap "counted across every map that names the
  repository". Its Resolution built a cap keyed by the claim `repo_key` of
  the map: every map *of* the repository shares it, but a ticket of another
  map that *names* the repository is neither gated by it nor counted in its
  in-flight. This plan fixes both sides.
  `programme launch` writes the charged repository keys on the launch record
  (`charged`, serde default empty), and `in_flight(key)` counts a record when
  `charged` holds `key`, or when `charged` is empty and `repo_key == key`. No
  other map's files are read.

## Phases

### Phase 1: the gate charges the ticket's repositories

Files: `crates/greenlift/src/cli/programme/drive/start.rs`,
`crates/greenlift/src/cli/programme/drive/queue.rs`,
`crates/greenlift/src/cli/programme/drive/bump_waits.rs`,
`crates/greenlift/src/cli/programme/drive/prepare.rs`,
`crates/greenlift/src/cli/programme/drive.rs` (`PassDisk`, tests),
`crates/greenlift/src/cli/programme/launch.rs`,
`crates/greenlift-programme/src/programme/launch/record.rs`,
`crates/greenlift-programme/src/programme/worktree_budget.rs`.

1. **Which repositories a ticket is charged to** (`start.rs`). A new
   `Pass::charged(id) -> Charge`, `Charge::Own` or `Charge::Elsewhere(names)`.
   It reads `self.cluster.tickets[id].repos`, which is `Some` only when the
   ticket writes `repos`, with the map's own checkout named `self.repo`.
   `Elsewhere` when that list is non-empty and does not hold `self.repo`;
   else `Own`. A ticket the pass cannot place (no entry) is `Own`: today's
   behaviour. A ticket naming any repository whose budget is off (no
   footprint, no checkout) is also `Own`, so it is never less bounded than
   today.
2. **Another repository's budget** (`start.rs`). A new
   `Pass::budget_of(name) -> Option<Budget>`: the directory is
   `<root>/<name>` (the root `PassDisk` now keeps, `loaded.root`, the same
   root the main-red guard and the cloner use). Its key is
   `claim::repo_key(load::git_common_dir(gate, dir))`, cached per name for the
   pass. The footprint, in-flight and `Budget::of` are read as
   `worktree_budget()` reads them, with the pass's `free` and `floor`. Any
   part unread (no checkout, no git dir, no footprint) leaves that
   repository's budget off, as f200 does for a map with no footprint.
   `worktree_budget()` becomes `budget_of` over the map's own key.
3. **The walk's gate** (`queue.rs`, `Walk::start`). For a Mac start:
   - an `Own` ticket goes through `has_worktree_room` as today, but the
     count it subtracts is the pass's own-charged Mac starts (a new
     `Pass::own_launched`, raised in `start_candidate` when an `Own` ticket's
     start is `Launched` on the Mac, dry runs included),
     not every Mac start: an elsewhere start no longer eats the map's room;
   - an `Elsewhere` ticket skips the map's budget and `mac_over`. Each named
     repository is checked as `has_worktree_room` checks the map's: the
     walk's elsewhere starts charged to it (a `BTreeMap<String, usize>` on
     the walk) are fewer than the `allowed` first read in this walk, and a
     fresh read still allows more than 0 (never fresh `allowed` minus the
     count, which would subtract a recorded launch twice). When one is full,
     that ticket alone waits (`kept_back`, `Reason::WorktreeBudget`), and the
     map's other tickets go on. Since the map prints one wait cause, the walk
     also says, per held ticket, `skipped <id>: worktree budget (<name>
     allows 0); see greenlift programme reap --all --dry-run` (pushed to
     `said`, in walk order).
2b. **What a launch charges** (`launch/record.rs`, `launch.rs`,
   `worktree_budget.rs`). The Own/Elsewhere rule of step 1 and the key
   resolution of step 2 live in `worktree_budget.rs` as one function, used
   by the pass and by `programme launch`, so a hand launch or a relaunch
   records the same charge. `LaunchRecord` gains
   `#[serde(default, skip_serializing_if = "Vec::is_empty")] charged:
   Vec<String>`, the claim keys of an `Elsewhere` ticket's repositories;
   empty means the record's own `repo_key`, so old records read as today and
   `RECORD_VERSION` stays. `in_flight(K)` counts a running record whose
   `charged` holds K, or whose `charged` is empty and `repo_key` is K. So the
   map is not charged for a running elsewhere launch, and each named
   repository is, across passes.
4. **Published demand and the capped line** (`queue.rs` `open_line`,
   `start.rs` `note_budget`). `admissible` is `min(allowed, own ready) +
   elsewhere ready whose named repositories all allow more than 0`, so a map
   whose own budget is 0 still asks for the elsewhere tickets that can run.
   The `worktree budget: … starting N of M ready` line and its episode count
   the map's own-charged tickets only: N is `own_launched`, M the
   own-charged ready ones.
5. **Bump waits** (`bump_waits.rs` `observe_budget`). An `Elsewhere` bumped
   ticket reads the named repositories' budgets, and its wait text names the
   one that is full (`worktree budget (homelab allows 0)`), so a bumped
   elsewhere ticket is no longer said to wait on the map's budget.
   `Observed::Refused` carries the full repository's name, used by
   `budget_text` and `ticket_bump_stuck`; an elsewhere ticket never takes the
   map's `mac_over` cause. For an `Own` ticket, `observe_budget` and the capped
   line's `starting N` use `own_launched`, not `mac_launched()`.

## Verification

- New test in `drive.rs` tests, beside `footprint_pass`: a map of repository
  `happier` (key `k`, 7 GB footprint, budget 0 at 27 GB free over a 20 GiB
  floor) holds 2 ready own tickets and 1 ready ticket with
  `repos = ["b"]`, where `<root>/b` is a git repository whose key has a
  33 MB footprint. The pass claims exactly the `b` ticket; the capped line
  says `starting 0 of 2 ready`; the published demand is 1.
- Its mirror: `b`'s budget is 0 too: nothing is claimed, and the report says
  why for the `b` ticket, though the map's own budget is also 0
  (`skipped <id>: worktree budget (b allows 0); see greenlift programme
  reap --all --dry-run`), and the published demand is 0.
- Running launch: the map allows exactly 1 and a running record has
  `charged = [b's key]` under the map's `repo_key`. A pass claims 1 own ticket,
  and `b`'s `in_flight` reads 1.
- A record with no `charged` still counts under its `repo_key`.
- A bumped `b` ticket with `b` full writes the wait
  `worktree budget (b allows 0)`.
- The existing f200 and `bump_waits` tests keep their assertions.
- The `PassDisk` constructors in the tests, `drive/bump_waits/tests.rs`
  included, gain the root field.
- `cargo test -p greenlift` (drive and bump-wait modules), then the
  repository's pre-push gates via `amont land`.

## Non-goals

- No change to how a footprint is measured, or to the floor: an elsewhere
  session's 31 MB checkout is already dropped by the quarter-of-largest rule
  of `Footprints::add`.

## Code review

- relais: backend, lang:rust, architect (unix, tui left out: the only output change is one wait text)

## Out of scope

- A charge for the map-repository checkout of an elsewhere ticket: measured
  at 31 MB, left to the disk floor.
- `relais programme launch` and `relaunch` checking the budget (an f200
  follow-up already).

## Full reviews (reference)

- architect (sonnet): r1 approve-with-changes (blocking: map still charged via in_flight; high: b's in_flight; high: elsewhere measures in map footprint; medium: stuck text), 52k, 43 s. r2 approve-with-changes (high: reap/give-back measures, settled by the quarter-of-largest rule; medium: newest record per (repo_key, slug, ticket), carried), 65k, 20 s.
- backend (sonnet): r1 approve-with-changes (blocking: `charged`; high: no-footprint repo stays Own; medium x3; low x1), 66k, 60 s. r2 approve-with-changes (medium: remove step 6, accepted; lows 8-10 carried), 75k, 28 s. Final body: approve-with-changes, no new blocker.
- lang:rust (sonnet): r1 rework (blocking: `charged`; high: b's in_flight; medium x2; low x1), 59k, 76 s. r2 approve-with-changes (medium: step 6, moot; low: test the stuck detail, carried), 74k, 28 s.
- po (sonnet): r1 approve-with-changes (blocking + high: in_flight by charged), 49k, 38 s. r2 approve-with-changes (high: three measuring points, settled as architect's), 64k, 27 s.
- tui (sonnet): r1 approve-with-changes (high: per-ticket skipped line; medium x3), 43k, 30 s. r2 approve-with-changes (lows: name the repo in the capped line when mixed; code-review note), 53k, 15 s, carried.
- unix (sonnet): r1 approve-with-changes (high: skipped line; medium x2), 51k, 31 s. r2 approve (low: code-review note, carried), 63k, 16 s.
- codex: not run (ticket session).

Carried into implementation: architect r2#2 (newest launch record kept per (repo_key, slug, ticket)); lang:rust r2#2 (test that ticket_bump_stuck names b); tui r2#1 (capped line names the repository when elsewhere tickets are ready too); tui r2#2, unix r2#1, backend r2#9 (code-review note lists the skipped line; unix and tui sat on the panel); backend r2#8 (Goal: a repository with no budget keeps the ticket Own); backend r2#10 (picture shows `charged`).

<!-- panel: repos=relais reviewers=architect,backend,lang:rust,po,tui,unix body-sha=2f9a1f9ad675 -->
