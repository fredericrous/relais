---
status: done
plan-id: p-01M9ZDFYTTTEGBR76G5JM88SAZ
branch: fix/drive-leaves-nothing-for-person
repos: [relais]
adrs: []
---
# Nothing left for the person: the drive files, decides or does every leftover

## Review panel
📄 Full reviews: [2026-12-16-drive-leaves-nothing-for-person.reviews.md](2026-12-16-drive-leaves-nothing-for-person.reviews.md)
👉 **Decide:** keep the ×1.40 growth? The extra medium-severity text (own notify wording, one `left:` grammar, the test list) guards against false `left_missing` alarms; else trim it to the high fixes.
📍 relais · 4 phases · 1 release · next: worktree-task on relais. Panel: backend, rust, architect, po, tui, unix (sonnet-5-5), codex.
**Changed by review:** checks only folds launched with the rule (`left_checked`), one `Vec<Finding>` per run; bounded filing (reuse, depth 1); the fold reads a truncated answer in full and ticket sessions report, never file.
**Verdicts:** round 2: 2 approve, 4 approve-with-changes; codex 2 high applied; 17 carried; words 1367 → 1919 (×1.40); remove 0, merge 1.

## Picture
```
 today                                after this plan
 -----                                ---------------
 ticket session                       ticket session
   |  DONE + "Still open, yours"        |  does the steps its plan names
   v                                    |  DONE + left: filed t80; hitl -
 fold (small model)                     v
   |  files only "follow-ups"         fold (small model)
   v                                    |  every leftover: file | decide
 person reads the list (or never)       |  | hitl ticket (secret/sudo)
                                        v
                                      left: line --missing--> events.jsonl
```
A leftover item used to end as a list for the person, and after this plan
every brief sorts it into done, filed, decided or a hitl ticket, and a fold
with no `left:` line is recorded as `left_missing`.

## Context

Programme drives often end a run with a list addressed to the person: "Still open, and
yours", "still a person's job", "that choice is yours", "yours to edit", "I noticed it and
did not file it as a follow-up", or an item noted only in an inbox. The person wants the
drive fully automatic. The drive judges each leftover itself. It does each step a machine
can do, files the rest as tickets, and decides the choices itself. Only a secret, sudo or
a physical step stays with the person.

Evidence (state dir `~/.local/state/relais/`):
- homelab t65 (`launches/da7a1a25…json`) reported `DONE 2099` with two lists. The first,
  "Still open, and yours", holds: re-run bootstrap on 3 clusters, run
  `reflector-audit.sh`, delete stale copies. The second holds five review findings carried
  without a fix. Its fold (`drive/1842…-follow-ups/runs/648a38b0…`) called the live
  rollout "still a person's job" and filed nothing. homelab `origin/main` holds no ticket
  for any of those items.
- The same pattern shows across ~10 maps' fold, judge and drained runs: greentopo
  `NPM_TOKEN` "you still need to delete", greengate "yours to edit in tag-release
  SKILL.md", greensummit "that choice is yours" plus an inbox line, relais "did not file
  it as a follow-up", blue-factory "The person's steps", cve-lane "a grilling for the
  person", and runs that end with "the merge, the fast-forward … are still to do".

Root causes, all in brief text:
1. The ticket brief (`launch.rs::brief`) and the skill's protocol step 6 ask for
   "follow-ups" in the report. Nothing forbids a list for the person, and nothing
   requires the session to finish the steps its own plan names.
2. The `Done` fold brief says "file each follow-up". The small model does not read
   "yours", "still open" or "carried review findings" as follow-ups.
3. The `Drained` brief asks the Handoff for "the person's steps", which invites these
   lists.
4. The `Held` and `Ended` briefs send "a decision" to `HELD person`. In a drive, the
   agent decides (ADR-0080).
5. The root-session briefs (`roots.rs`) say "when it needs the person, stop", with no
   sorting step first.

## Phases

### Phase 1: one shared rule text (`crates/greenlift-programme/src/programme/drive.rs`)

Add `pub const LEFTOVERS_RULE: &str` in `crates/greenlift-programme/src/programme/drive.rs` (beside
`DRIFT_BRIEF`). It sorts every item an answer would leave undone, under any heading
("still open", "yours", "next steps", "not done", "by hand", carried review findings, a
choice, an inbox note):

- Do it: a step that a tool on this host can do and that the ticket or its plan names,
  destructive or not, since the panel reviewed that plan (run the command, merge on
  green, fast-forward, remove the worktree, re-run the rollout). Ticket sessions only; a
  fold never executes.
- File it: anything else a machine could do, as an `afk` ticket named by id. This
  covers implementation-review findings the session left unfixed (a plan panel's carried
  findings stay in the plan, per `work.programme-map`), and any unplanned step,
  destructive ones above all, so that their plan names them. The ticket goes in this map
  when the item lies within the Destination, else in the follow-ups map of the repository
  concerned. An inbox line counts only once the run files it at its boundary, as
  `work.programme-map` already requires; a line in a summary never counts.
- Decide it: a choice. Take the recommended option and record
  `decided-by: agent (ADR-0080)`. When the choice is too big for this run, file a
  `grilling` ticket, which the drive also decides. The exception is the Goal-anchor
  `contradicts` path, which stays the person's as today.
- Hold it for the person: only a secret the agent cannot read, sudo, a physical
  step, or rework that survives (as `work.programme-map` holds it). File it as a `mode = "hitl"` ticket with the exact commands and name it.
- Never address a list to the person ("yours", "you need to", "for the person"). End
  with one plain ASCII line, `left: none` or `left: filed <ids|-> ; hitl <ids|->`.
- Bound it: before filing, look for an open ticket with the same subject in the map and reuse its id. A ticket filed by a fold or a `grilling` ticket files no further `grilling` ticket (depth 1), and a retried fold files nothing twice.

### Phase 2 (same PR and release as Phase 1): the rule in each brief (`crates/greenlift-programme/src/programme/launch.rs`, `crates/greenlift-programme/src/programme/drive.rs`, `crates/greenlift-programme/src/programme/watch/roots.rs`)

- `programme/launch.rs::brief`: append `LEFTOVERS_RULE` (do / file / decide / hold). A
  ticket session keeps its rule of touching no other ticket and no map section: its
  "file it" and "hold it" items go in its report under one plain `leftovers:` heading, and the
  fold files them (as "Who writes the map" already has it). A test checks the combined
  launch brief keeps that restriction. A
  ticket whose acceptance cannot hold until a step it can do is done does that step
  before `DONE`. A ticket that needs a secret, sudo or a physical step reports
  `HELD person:` instead.
- `programme/drive.rs::brief`:
  - `Done`: replace "file each follow-up" with "file / decide / hold" under the rule,
    over the whole answer and the Resolution, including implementation-review findings the session left unfixed (plan-panel carried findings stay in the plan). The embedded answer currently retains only its last 6,000 characters. Extend `Said` and its construction in `crates/relais/src/cli/programme/drive.rs` to supply the source result path and indicate truncation. For truncated answers, require reading the complete result before classification; an unavailable source is incomplete input, never evidence for `left: none`. Keep the inline tail bounded. Add a regression fixture with a leftover only before the cutoff, verify the brief supplies the readable full source and instruction, and include that fixture in the behavioral replay.
  - `Held` and `Ended` (generic, stranded, merged-stranded): remove "or a decision" from
    `HELD person`. A decision is taken, or filed as a grilling ticket.
  - `Drained`: the Handoff lists the work done, the held tickets with their reasons, and
    the person's steps only as the filed hitl tickets. Any machine step the Handoff would
    list is filed first.
  - Every event brief (`Done`, `Held`, `Ended`, `Drained`; only `Done` folds are checked
    for it in Phase 3) ends with one plain ASCII `left:` line, after any `drift:` line and
    just before the report line; a test fixes that order on the anchored `Done` brief.
- `programme/watch/roots.rs`:
  - `resume_prompt`: sort with the rule before `HELD`.
  - `wait_brief`: its hold bullet drops "a decision". A decision the transcript can
    answer is answered with the recommended option.

### Phase 3: a recorded `left:` line, like `drift:` (`crates/greenlift-programme/src/programme/drive.rs`, `crates/relais/src/cli/programme/drift.rs`, `crates/greenlift-programme/src/programme/notify.rs`)

- `drive.rs`: add `pub fn parse_left(answer) -> Option<Left>`, modelled on `parse_drift`
  (last `left:` line; grammar `left: none` or `left: filed <ids|-> ; hitl <ids|->`, the
  one grammar `LEFTOVERS_RULE` teaches; a malformed line returns `None`, so it counts as
  missing). It shares the line reader and sanitising of `parse_drift`.
- `cli/programme/drift.rs::read`: in the same once-per-entry loop over finished `Done`
  runs, a fold answer with no `left:` line appends `left_missing` to `events.jsonl`, on
  every map, anchored or not. `read` builds a `Vec<Finding>` per entry (a fold can need
  both a drift event and `left_missing`), appends each through the sink, and sets
  `drift_said` only after all succeed. Only entries whose run was briefed with the rule
  are checked (a `left_checked` flag on `Entry`, serde default false), so legacy folds
  raise nothing. It is recorded only, and holds nothing.
- `programme/notify.rs`: list `left_missing` with `drift_missing` among the unchecked
  lines (line ~441), with its own text, "no left line; check the fold's answer", so the
  two kinds read differently. Update the `unchecked` field doc (it says "no drift line"). A
  test asserts `left_missing` never pages, as `drift_missing` does (notify.rs:605).

A filed `hitl` ticket must reach the daily digest as a step only the person can run
(ADR-0105). Implementation checks the path it takes today (a held ticket's `ticket_held`
line) and adds a digest line from the `left:` hitl ids only when none exists.

### Phase 4: the skill text (`claude-plugin/skills/programme/SKILL.md`, `changes/`)

In `claude-plugin/skills/programme/SKILL.md`:
- Ticket protocol step 6 reports `DONE <PR>` with the `left:` line and no list for the
  person.
- "Held, not failed" drops decisions from the hold reasons.
- "Who writes the map" names the rule (file / decide / hold) instead of "new tickets for
  the follow-ups".
- The Drive bullets name `left_missing`.

Add a `changes/` fragment.

## Files

- `crates/greenlift-programme/src/programme/drive.rs`: `LEFTOVERS_RULE`, the `brief` arms,
  `parse_left`, tests
- `crates/greenlift-programme/src/programme/launch.rs`: `brief`, its test
- `crates/greenlift-programme/src/programme/watch/roots.rs`: `resume_prompt`, `wait_brief`, tests
- `crates/relais/src/cli/programme/drift.rs`: `read`, `Finding::LeftMissing`, tests
- `crates/greenlift-programme/src/programme/notify.rs`: the unchecked list
- `claude-plugin/skills/programme/SKILL.md`
- `changes/<fragment>.md`

## Verification

- New and extended unit tests, as the existing brief tests do
  (`the_brief_names_the_event_and_the_ticket_and_ends_with_the_report_line`,
  `the_brief_names_the_ticket_both_sessions_and_the_last_line`, roots wait brief tests):
  - every event brief and the launch brief contain the rule and the `left:` line;
  - no brief says `a decision` in a `HELD person` reason;
  - `Drained` no longer asks for "the person's steps" as free text;
  - `parse_left` reads `none`, id lists and a missing line;
  - `drift::read` appends `left_missing` exactly once for a fold with no `left:` line,
    nothing for `left: none` or a legacy entry, two events for a `contradicts` fold with
    no `left:` line, and 0 on a second pass; an unanchored map is covered.
  - These tests pin the format only; whether the drive stops leaving lists is the
    baseline and success count below.
- `cargo test -p relais` and the repo's greengate pre-push checks, locally, before the
  push.
- Baseline before release: count DONE and Drained answers in the last 20 runs under `drive/*/runs/` that contain a list for the person. Success: 0 of the next 10 folds do. Rollback: more than 1 in 10 hitl tickets filed for a non-secret, non-sudo, non-physical reason, or a median above 5 tickets filed per fold.
- Live check after the release: replay the t65 answer through the `Done` fold brief.
  (f215: `relais programme replay` builds that brief and was run on t65's answer; the fold's own `left:` needs a model run it does not make, so this check stays the person's or a later drive's.)
  Expected: tickets filed in the homelab follow-ups map, every id in its `left:` line on
  `origin/main`, and no list for the person. Also `relais programme drive <slug> --dry-run`
  on one map.
  Then, after the next real `DONE` fold, read its run's answer under
  `drive/*/runs/` for a `left:` line, and check `events.jsonl` for any `left_missing`.
- Backfill, done when the ticket ids are named in the PR and visible on homelab `origin/main`, as homelab follow-ups tickets (afk): the t65 live
  rollout (bootstrap re-run, audit, stale-copy deletion, as a plan-named step) and its 5
  carried review findings.

## Non-goals

- No keyword heuristic that routes a `Done` to the large model. The `left_missing` count
  shows whether the small model follows the rule. Revisit when that count is non-zero
  over a week.

## Code review
- relais: backend, lang:rust (unix, tui left out: only brief text and one digest line change, no command or flag; homelab is touched only by filed backfill tickets; architect left out: no new module or cross-repo contract, one event kind beside `drift_missing`)

## Implementation review

Round 1 on tree 5cb2e1c9fa68 (HEAD 3032070c5): implementation-review (opus), code-review-backend and code-review-language lang:rust (sonnet), all approve-with-changes.
- Fixed: the hitl ids of a `left:` line now reach the digest (`left_hitl` event, listed under held); `left_missing` is appended before `drift_contradicts`, so a failed second append repeats only a line the page identity absorbs; `parse_left` keeps the case of ids, requires a separator after `filed` and `hitl`, and `Left::None` is `Left::Clear`; a `HELD wait` fold owes no `left:` line; rework that survives is no longer a hitl ticket in `LEFTOVERS_RULE`; the `HoldClass::Person` doc; the stranded `Ended` arms join the no-decision test; the feature rule in `features/work-programme-tickets.md`.
- Carried (low): `Said.truncated` could be derived from `answer`; the two `match event.kind` blocks in `brief` could merge; no test drives `left_checked` through the launch path.
- Verification: `cargo fmt`, `cargo clippy -D warnings` clean; the lib and bin tests of the touched modules pass; `cargo test -p relais` passed 398 of 399 before the rebase onto the `greenlift-programme` crate split; after it, on tree 4189acfb72fc, `cargo clippy --workspace --all-targets -D warnings` is clean and `cargo test -p greenlift-programme -p relais --lib --bins -- programme` passes, the one failure (`release_scenarios::bounded_change_end_to_end_…`) fails the same way on the unchanged base tree. The baseline count, the t65 replay and the homelab backfill run after the release.

<!-- panel: repos=relais reviewers=backend,lang:rust,architect,po,tui,unix,codex body-sha=9e9ae2829524 -->
