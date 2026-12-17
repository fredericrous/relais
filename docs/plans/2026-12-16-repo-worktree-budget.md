---
status: done
branch: prog/follow-ups/f200-repo-worktree-budget
repos: [relais]
ticket: relais:follow-ups/f200-repo-worktree-budget
plan-id: p-01MA05Y0NF4BTT4DG1FC43KJT0
---
# A repository's ticket worktrees stay under a disk budget

## Review panel

- none — approve if a measured footprint and a 24 h dependency give-back keep a heavy repository's worktrees above the floor.
- 📍 relais · 1 PR · next: implement in this branch. Panel: architect, backend, rust, po, tui, unix (sonnet), codex.
- **Changed by review:** cold start measured at each session's end; demand to capacity clamped to the budget; give-back gates (symlinks, dry run, rename).
- **Verdicts:** round 3 delta 5 approve-with-changes, 1 approve; 15 carried into implementation; words 1102 → 1669 (×1.51, the blocking cold start and gates); remove 0, merge 0.
- 📄 Full reviews: [2026-12-16-repo-worktree-budget.reviews.md](2026-12-16-repo-worktree-budget.reviews.md)

## Picture

```
 tick pass (one map)                       <state>/orchestrator/
 -------------------                       ---------------------
 read_launches -- held, ended >=24h --+    footprints.json
 reap_closed  -- removes, measures ---+-->   repo_key -> last 5 sizes
 give_back    -- deps of held, -------+         | max
                 measures, removes              v
 start_ready: free from capacity  -+   budget = (free - floor) / footprint
              cap by budget  <-----+--         - in-flight in the repo
                 | capped                       (launches/, every map)
                 v
     stdout + pass.log + one worktree_budget event per episode

 ticket session: git push prog/<slug>/<id>  -->  then  HELD <reason>
```

The picture shows where each size is measured, where the budget caps a
pass, and the push that now comes before a hold.

## Goal

Ticket f200 asks how the drive keeps one repository's ticket worktrees from
filling the disk. On 2026-12-13 seven happier tickets each made a 7.3 to 7.6
GB worktree. All seven were held and kept their worktrees, two of them with
unpushed work. Free space then fell under the floor and every programme on the
host stopped.

The follow-ups map has no `## Goal anchor`, so there are no goals to copy.

## Decisions

1. **A measured per-repository budget, with no declared one.** It is a
   per-repository clamp on how many ready tickets a pass admits, applied
   after the host figure from `relais programme capacity`. It narrows
   ADR-0105 on purpose: the host figure counts slots, not bytes. It is not
   a second capacity source.

   Each pass reads one footprint per repository: the largest of the last 5
   measured ticket worktrees, recorded in
   `<state>/orchestrator/footprints.json` and keyed by the claim `repo_key`.
   A size is the full worktree's `greenlift_core::disk::tree_bytes`, the
   figure reap's `Removed(bytes)` already uses, and it is taken before any
   removal. It is taken at three points:
   - **the end of a ticket's session**: once per session, when a pass sees
     that a launch is over and its `prog/<slug>/<id>` worktree is in the
     repository. The first held tickets therefore set the footprint as soon
     as they end, which is the 2026-12-13 cold start;
   - the reap of a closed ticket's worktree (t42);
   - the dependency give-back below.

   Two kinds of size are never recorded:
   - a size of 0;
   - the size of a worktree whose dependencies were given back (a marker in
     its private git dir).

   A hardlink-heavy store makes the footprint too high, which is the safe
   direction.

   The pass starts at most `floor((free - floor) / footprint) - in_flight`
   tickets, in bytes. The floor is the drive's `RELAIS_DISK_FLOOR_GIB`, not
   the ADR-0015 run floor. `in_flight` counts the running launches of every
   map whose `repo_key` is this repository, read from `<state>/launches/`.
   - A held worktree is not counted: its bytes are already missing from
     `free`.
   - Each in-flight session reserves a whole footprint, since it may still
     be installing. Its bytes already written are also gone from `free`, so
     this over-counts on purpose.
   - With no footprint the budget is off, as today, and the floor stands
     behind it. The capacity line in `pass.log` gains `budget=<n>` or
     `budget=off`.
   - Two maps of one repository can pass at the same moment and both start.
     That race is accepted, with the floor as the backstop.

   A pass that the budget caps behaves like this:
   - It exits 0, like any other pass.
   - It prints, on stderr and among its report lines:
     `worktree budget: <repo> allows N more (free X, floor Y, footprint Z, in flight K); starting M of R ready; see 'relais programme reap --all --dry-run'`.
   - It appends one `worktree_budget` event per episode to `events.jsonl`,
     with a marker in the programme's state dir, the way `scope_tripwire`
     does. The event's fields are `repo_key`, `free_bytes`, `floor_bytes`,
     `footprint_bytes`, `in_flight`, `allowed` and `ready`. The digest counts
     it under "other".

   Why not a declared budget: no file stays true for every map of a
   repository. Why not an APFS clone (`cp -c`) of the live checkout's
   `node_modules`:
   - it is macOS-only;
   - it is right only when the lockfile matches the live checkout's;
   - its blocks become real as soon as `yarn install` writes them.
2. **A HELD report pushes its branch first.** The launch brief and the
   skill's "Held, not failed" section both tell the session to run
   `git push origin prog/<slug>/<id>` before it writes `HELD`, as a size
   handoff already does, through `amont land` when the gate asks for it.
   The pass also checks the result. A `ticket_held` event gains
   `pushed: true|false`: whether `origin/prog/<slug>/<id>`, as last
   fetched, holds the worktree's HEAD. An unpushed hold prints
   `held, unpushed: <id>`.
3. **A held ticket gives back its dependency directories after 24 hours.**
   It gives back only those, never the whole worktree. t42's rule stands: a
   held ticket keeps its worktree, and a relaunch continues there and
   reinstalls.

   An open ticket is a candidate when no session runs on it and its newest
   launch ended (exit file mtime, else launch time) 24 h or more ago. For a
   candidate, the step looks for these directories within 3 levels:
   - `node_modules`, `target` and `.venv` (its own list; admission's
     private `DETECTED_DEP_NAMES` has no `.venv`);
   - each one a real directory, never a symlink;
   - each one confirmed ignored by `git check-ignore -q -- <path>`, one
     argv per path, so no output is parsed.

   It removes them only when all of these hold:
   - the worktree passes reap's local gates: a clean tree, no process
     inside, not locked, no `.no-sweep`, its own top level;
   - HEAD equals `origin/prog/<slug>/<id>` as last fetched. The step
     fetches nothing, and a stale ref only keeps the directories.

   The local gates are checked again right before the removal. Each
   directory is renamed to a sibling `.relais-give-back-<pid>`, then
   deleted. An interrupt therefore leaves no half `node_modules`, and the
   next give-back deletes any leftover. Under `--dry-run` it prints
   `would give back` and writes nothing: no removal, no footprint, no
   marker. A candidate it keeps is said as
   `kept <branch> dependencies: <why>` only under `--dry-run`.

## Steps

1. `crates/relais/src/programme/worktree_budget.rs` is pure except for its
   store.
   - `Footprints` read and record. The store keeps the newest 5 per
     `repo_key`, each with its session or branch. It is written atomically
     under `<state>/orchestrator/footprints.lock`. A corrupt file reads as
     empty, with a stderr warning.
   - `allowed(free, floor, footprint, in_flight) -> Option<usize>`, which
     is `None` when the footprint is 0.
   - `in_flight(launches_dir, repo_key, now)` counts the newest record per
     (slug, ticket) that `record::judge` reads as `Running`.

   `crates/relais/src/programme/launch/record.rs` gets `read_all`, the
   parsing loop of `read_programme`, which now calls it with a filter.
2. Reap measures (`crates/relais/src/programme/reap.rs`,
   `crates/relais/src/cli/programme/reap.rs`). `reap_step` and `reap_with`
   take the `repo_key` and record each `Removed(bytes)`, unless the
   worktree carries the give-back marker.
3. `crates/relais/src/programme/reap.rs` adds `give_back(request, runner)`
   with the gates of decision 3, and `measure(repo_dir, slug, id)` for a
   session's end. The pass calls `give_back` after `reap_closed`, under the
   same `reap.lock`.
4. `crates/relais/src/cli/programme/drive.rs`:
   - `Pass` carries the `repo_key`, the free bytes and the floor;
   - `start_ready` reads the budget first and passes
     `--ready min(ready, allowed)` to capacity, so a disk-blocked map
     publishes no demand that standing maps would yield to (ADR-0017). It
     then clamps `take(answer.free)` and notes the episode;
   - `read_launches` keeps each open, non-running ticket's newest ended
     session, which is measured once and becomes a give-back candidate;
   - `settle` adds `pushed` to `ticket_held`.
5. `crates/relais/src/programme/launch.rs` (the brief) and
   `claude-plugin/skills/programme/SKILL.md` get the push-before-HELD rule.
6. `features/work-programme-tickets.md` gets Rules for the budget, the push
   and the give-back. Its stale "20 GiB by default" becomes 15 GiB (#1104).
7. `docs/programmes/follow-ups/f200-repo-worktree-budget.md`: the
   Resolution, `status = "closed"` and a `gist:` line.

## Verification

- Replay of 2026-12-13: 7 ready tickets in one repository, a 7 GB
  footprint, 27 GB free, and the floor set explicitly to 20 GiB
  (21.47 GB). The pass launches 0 and prints the budget line. It appends
  one `worktree_budget` event, and a second pass appends none.
- Cold start: an empty `footprints.json`, and 3 ended sessions whose
  worktrees hold 7 GB. The pass records the footprint, and the next pass
  caps.
- 45 GB free over the same floor, with 1 session in flight, admits 2
  (floor(23.5/7) - 1). The marker clears when no cap applies.
- `allowed` and `Footprints` unit tests:
  - units and saturation;
  - a footprint of 0 means off;
  - the max of the last 5;
  - a corrupt file reads as empty.
- `in_flight` counts another map's running records in the same
  repository, and not another repository's.
- `give_back` on a real temporary repository:
  - a pushed, clean worktree whose session ended 25 h ago loses its ignored
    `node_modules`;
  - each of these keeps it:
    - an unpushed HEAD;
    - a tracked `target/`;
    - a dirty tree;
    - a symlinked `node_modules`;
    - a session that ended 23 h ago;
    - a running session;
  - a dry run removes and writes nothing.
- A reap records a footprint, but not for a worktree that was given back.
- `ticket_held` carries `pushed`. The brief tells the session to push
  before `HELD`.
- `cargo test -p relais` and clippy, through the gate. Piloted:
  `relais programme reap --all --dry-run` and
  `relais programme drive follow-ups --dry-run` on this host.

## After release

- Count `worktree_budget` episodes, `disk_low` events and unpushed holds
  over the first week (a follow-up ticket filed in the report).
- Roll back the clamp if it caps a pass whose free space is above the
  floor plus 2 footprints.

## Non-goals

- A declared per-repository budget in config.
- Removing a held ticket's whole worktree.
- The budget in `relais programme launch` itself. A held event's model run
  that relaunches a ticket bypasses the clamp. That run is bounded by the
  judgement caps (3 a pass) and the floor, and it is filed as a follow-up.
- A notifier page for `worktree_budget`: the digest counts it under
  "other".
- Tickets whose worktree is in a repository other than the map's. This is
  t42's limit, left to the hourly sweep.
- The id clash with the `f171-held-f200` branch's own f200, reported as a
  follow-up.

## Outcome

- Replay of 2026-12-13 (`the_replay_of_2026_12_13_starts_nothing_and_says_why_once`): 7 ready, 7 GB footprint, 27 GB free over 20 GiB → 0 claims, `--ready 0`, the budget line, 1 event, and none on the second pass; 100 GB free → 7 claims, marker cleared. Passed.
- Cold start (`an_ended_session_sets_the_footprint_once_so_the_next_pass_is_capped`): one ended session's worktree is measured once, and the next `start_ready` claims 1 with `--ready 1` and the budget line. Passed.
- In flight in another map → 2 of 3 admitted; no footprint → budget off, `budget=off` in pass.log. Passed.
- Give-back on real temporary repositories: pushed and clean after 25 h loses its ignored `node_modules`; unpushed, tracked, dirty, symlinked, 23 h and running keep it; a dry run removes nothing; the candidate filter is tested on its own. Passed.
- The store: the last 5, the outlier floor over 30 days, corrupt moved aside, a newer format never overwritten. Passed.
- `cargo test -p relais --lib programme::` 428 passed, `--bin relais programme::` 99 passed, and clippy `-D warnings` clean. The full `cargo test -p relais` did not finish on this host (disk full at 205 MB free, then the time limit), so CI is its record.
- Pilot: `relais programme drive follow-ups --dry-run` with the branch binary → `pass: 1 launched, 5 events, 0 held`, budget off with no footprint yet (a dry run records none). The `reap --all --dry-run` pilot hit the time limit and printed nothing.
- The plan says the dependency directory is renamed to a sibling `.relais-give-back-<pid>`. The code renames it into the worktree's private git dir as `relais-give-back-<pid>-<n>`: that path is outside the tree, on the same filesystem, and `clear_leftovers` removes it.

## Implementation review

- Panel: implementation-review, backend, lang:rust, unix and architect. Round 1: all approve-with-changes. Two deltas fixed the findings (measure errors, marker first, check-ignore, typed sources, outlier floor with a 30-day window, Option repo key, exhaustive match). Final verdicts: backend, rust, unix and architect approve; implementation-review approve-with-changes.
- Carried: no settle test asserts `ticket_held.pushed` or the `held, unpushed` line, so only `pushed()` itself is tested (true and none). Follow-up.
- Deliberate: give-back keeps its own `DEP_DIRS` (a different purpose, plus `.venv`); `drive.rs` grows until the drive split; the runner is built in `Pass`; `Outcome` texts are report lines, which no caller matches.

## Code review

- relais: backend, lang:rust, unix, architect (tui left out: two report lines only)

<!-- panel: repos=relais adds=contract reviewers=architect,backend,language,po,tui,unix,codex body-sha=772af548e28a -->
