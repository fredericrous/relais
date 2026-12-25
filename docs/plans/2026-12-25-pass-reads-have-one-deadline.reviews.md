# Reviews: Pass reads have one deadline

Reviewers ran on sonnet. Codex did not review: its one launch ended on a usage
limit that lasts until 2026-12-26.

## Round 1 (body d8441a705bb1)

- backend, approve-with-changes (68k tokens, 106 s): 7 findings, 6 accepted.
  Rejected: a per-tick log of read time (the Resolution states the measure).
- lang:rust, approve-with-changes (74k, 82 s): 3 findings, 2 accepted.
  Rejected: thread a `Result` through the later reads (conflicts with
  backend: they degrade).
- tui, approve-with-changes (50k, 45 s): 4 accepted.
- unix, approve-with-changes (66k, 92 s): 5 findings, 4 accepted. Rejected: a
  read wrapper around the branch selection (the gate meters itself).

## Round 2 (body 3fad4cd71574)

- backend, approve-with-changes (97k, 133 s): high, a `git_text` timeout would
  file a duplicate repair ticket: `git_text` left the plan.
- lang:rust (73k, 85 s), tui (45k, 47 s), unix (27k, 22 s):
  approve-with-changes, no blocker.

## Final body (05e7e799d507)

- backend: approve (20k, 15 s).

## Carried into implementation

1. backend: a held event whose preview read was cut is left unrun and
   unwritten, so the next pass judges it.
2. backend, lang:rust: tests for a cut in a later step (stranded keys kept,
   failure after `settle`), `driven_slugs` on a cut gate, and an early leave.
3. backend, tui: the hint drops `--no-fetch`, so it reaches a cut fetch.
4. tui: the hint starts with `time env`.
5. tui: the failure line names the later read that was cut.
6. unix: `<dir>` goes through `shell_quote`, tested with a space.

## Implementation review, round 1 (tree 7ea4e18c4d12): open findings

Blocking:

1. implementation: `Gate::enter` writes through a `&mut State` parameter; make
   it `State::enter(&mut self, now)` (`gitgate.rs:183`).
2. implementation: rename `wall_of`'s parameter `value` (`reads.rs:31`).

To fix:

3. backend, lang:rust (high): a fetch cut by the budget reports no leftover
   lock files, since `lock_files` is then refused its `rev-parse`; resolve the
   git common directory before the fetch, and test a shortened fetch.
4. backend: a cut at "the map" writes no `pass.log` line, because
   `report.own_dir` is not set yet (`prepare.rs:72`).
5. implementation, lang:rust: `tick.rs` falls back to the unbudgeted gate.
6. implementation: the driven-maps test does not reach the `was_cut` guard.
7. implementation: assert exactly one failure line in the end-to-end test.
8. tui: say how to raise the wall, in the failure line and in SKILL.md; print
   no "git cut" line before the failure when a later step is cut.
9. tui: `--json` gives the skip line as `reason` for a map that left early
   after a cut.
10. unix: name the variable in `drive --help` (`cli/mod.rs`).
11. lang:rust: one `Cut` enum for `cut` and `cut_at`; `Gate::cut` as
    `pub(crate)`; test the default through the fallback itself.
12. implementation: add to the Decision log the carried findings that changed
    the Behaviour, tick the phases, copy the results into Verification.
13. implementation, unix: `docs/features/work-programme-tickets.md` has no rule
    for the wall.

To decide: unix and tui want `--no-fetch` back in the by-hand command; the plan
panel had it removed so that a cut fetch can be reproduced.

## Round 1 findings, as fixed (rebased on origin/main)

1. `State::enter(&mut self, now)`; the permit paths call it.
2. `wall_of(set)`.
3. `fetch_origin` resolves the common git directory before the fetch;
   `a_fetch_the_budget_cuts_short_names_the_locks_it_left` tests it.
4. A cut at "the map" sets `own_dir` from the claim key, else from one
   unbudgeted `git rev-parse --git-common-dir` (`own_dir_after_cut`).
5. `drive_maps` hands `prepare` the target's index, and the tick takes that
   target's gate: no fallback.
6. `a_listing_that_answers_on_a_cut_gate_is_still_unknown`: the listing
   answers with no map on a spent gate, and only the guard makes it `None`.
7. The end-to-end test asserts one failure line and no `git cut` line.
8. The failure line says `set RELAIS_DRIVE_READS_WALL_SECS to raise the
   wall`, as SKILL.md does; `read_standing` and `driven_slugs` print no
   warning for a cut read.
9. `leave` judges the cut before it records the skip.
10. `drive --help` names the variable and its default.
11. `Cut` is one enum (`None`, `Unnamed`, `At`); `Gate::cut` is
    `pub(crate)`; the default is tested through `wall_or_default_of`.
12. The plan's Decision log, phases and Verification are filled in.
13. `features/work-programme-tickets.md` states the wall.

To decide: `--no-fetch` stays out of the hint, as the panel had it
(decided-by: agent (ADR-0080)).

## Implementation review, round 2 (delta, tree 4da31512227c)

- implementation-review (opus): approve-with-changes; backend (sonnet):
  approve-with-changes; lang:rust, unix (sonnet): approve; tui (sonnet):
  approve-with-changes. Round 1 resolved but for the points below.
- Fixed:
  1. tui: a named drive's fetch that the budget cut printed "fetch failed
     (timed out after 0 s); reading the last fetch" and the `--no-fetch` hint
     before the failure. `fetch_all` now skips a cut fetch
     (`FetchFailure::is_cut`) and names only the locks it left.
  2. implementation, backend: `own_dir_after_cut` ran git in the map
     directory, which may be absent on disk; it now runs in `checkout_of(dir)`
     and says on stderr why no `pass.log` line is written.
     `a_cut_first_read_still_finds_the_pass_log` tests both arms and a
     directory outside any repository.
  3. implementation, backend: the fetch test's budget is 5 s, the elapsed
     bound 20 s.
  4. implementation: the negative run of the end-to-end test (the
     unbudgeted gate) was done and is recorded in the plan.
  5. implementation: the Decision log says a map that leaves early after a
     cut is `failed` with no skip `reason`.

## Implementation review, round 3 (delta, tree 8767176a4433)

- implementation-review (opus): approve-with-changes; backend (sonnet):
  approve-with-changes; tui (sonnet): approve. Round 2 resolved.
- Fixed:
  1. implementation (blocking, types.exhaustive-matching): `is_cut` names
     every `FetchFailureKind` variant.
  2. implementation: a dry run does not look for `pass.log` after a cut.
  3. backend: `a_named_drive_whose_fetch_the_wall_cuts_fails_once` drives a
     named map whose fetch the 3 s wall cuts and asserts one failure line,
     no `fetch failed` and no `--no-fetch`; it fails with the `fetch_all`
     skip disabled.

## Code-review profiles with their briefs, round 1 (tree 644163cff7c9)

- unix: approve. backend, lang:rust, tui: approve-with-changes.
- Fixed:
  1. lang:rust (medium, types.variants-as-unions): a fetch the budget cut
     short is its own `FetchFailureKind::CutShort`, set where the wall is
     known; `is_cut` takes no gate, so a sibling's cut no longer hides a
     fetch that ran its full backstop.
  2. lang:rust (low, errors.typed-values): `standing()` returns `Unread`
     (`Cut` or `Failed`), and only a cut is kept quiet.
  3. backend (medium): the named-fetch test reads `pass.log` and asserts the
     `failed:` line with `cut at the map`.
  4. backend (low): after a cut, `read_stranded` lists the parked heads' keys
     and makes no event (`a_held_branch_makes_no_event_when_its_entries_were_cut`).
  5. tui (medium, 3): a later step's cut says "the pass's other steps ran,
     that one on its fallback".
- Deliberate:
  - tui 1: `next: relais programme drive <slug>` is the line every failed
    pass prints, and the tick retries on its own; the failure line above it
    names the variable and the command.
  - tui 2: the failure stays one line in the `timed out after <n> s` form the
    ticket asks for, as a probe's does; the prefixes are the drive's own.
  - tui 4: "wall" is the drive's word for these limits (`PROBE_WALL`,
    `START_WALL`), and the step names are the pass's own.

## Delta (tree 4f8ec6c99470)

- lang:rust, backend: approve. tui, implementation-review: approve-with-changes.
- Fixed:
  1. implementation (medium): `add_drained` makes no event on a cut gate, since
     the cut `read_stranded` marks no parked ticket
     (`an_approved_map_whose_reads_were_cut_is_not_drained`).
  2. implementation (low): the plan's Behaviour and the feature rule state the
     stranded step's no-event answer and the longer line.
  3. implementation (low): the named-fetch test asserts no `run with
     --no-fetch` again (that hint is printed off a terminal too).
  4. tui (low): the suffix reads "the pass ran to its end, with fallbacks
     from that step on".
