---
status: done
branch: prog/fleet-orchestrator/t68-pass-reads-have-a-deadline
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t68-pass-reads-have-a-deadline
plan-id: p-01MAPC6Y9A675Y8J0Q1NZMVJNH
---
# Pass reads have one deadline

## Review panel

👉 **Decide:** none — approve if 300 s for the sum of a pass's own git reads is the right bound (decided-by: agent (ADR-0080)).
📍 relais · 3 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit reached until 2026-12-26.
**Changed by review:** a budgeted gate per map replaces per-read wrappers; later cuts degrade, then fail after `settle`; `git_text` left to its own ticket.
**Verdicts:** 4 approve-with-changes twice, backend approve on the final body; 6 carried into implementation; words 977 → 1203 (×1.23); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-25-pass-reads-have-one-deadline.reviews.md)

## Picture

```
 today                               after this plan
 -----                               ---------------
 pass A: git git git ... (n x 30 s)  pass A: [budgeted gate] -300 s-> stop
           |  no bound on the sum              |  "timed out after 300 s"
           v                                   v
         pass B (late)                       pass B (same round)
```

A drive pass's own git reads used to run as long as their number allowed;
after this plan they share 300 s, past which the map's pass fails and the next
map's pass runs.

## Goal

A map with many `prog/` refs cannot hold a drive round through the reads the
pass makes itself. t51 bounded the pass's probes (the relais subprocesses) at
300 s each. The pass also reads git in its own process, where each git call
is bounded at 30 s (`GIT_TIMEOUT`) but their sum is not.

Measured on 2026-12-25, load average 13 to 16, installed relais 0.122.0, a
`git` shim on `PATH`: one dry-run pass of `fleet-orchestrator` takes 25 s and
183 git processes, 96 of them started by the pass itself.

## Non-goals

- The reads that order the round (`eligible`: `programmes_of` and
  `standings` of every map, before any pass) are not a pass's; they stay as
  they are and go in the report as a leftover.
- The reap, give-back and stranded steps run git through `reap::Runner`,
  with their own walls; unchanged.
- Fewer reads per pass: t60's question.
- The main-red guard's own `git grep` and `git show` (`git_text`) have no limit
  today. They need one, and with it a third answer: a timeout read as "no
  repair ticket yet" would file a duplicate. A leftover for its own ticket.
- No change to `GIT_TIMEOUT`, `PROBE_WALL` or any other command's reads.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- Each map's pass reads git through its own gate, which holds a budget of
  300 s (`READS_WALL`). The gate counts the time during which at least one of
  its git calls runs, so the probes, the start walk and the event runs between
  the reads cost nothing. A named drive's `git fetch` counts too.
- A git call gets the smaller of its own limit and what is left. With nothing
  left no git process starts. Both are a cut, which the gate remembers.
- A cut in the setup reads (`claim_target_read`, the second load,
  `read_parked`, the main-red guard's `repos_of`) fails the pass before it acts
  on the answer, even when a caller turned the failure into "no such ref":

  ```
  relais/p: drive failed: programme drive: programme git reads: timed out after 300 s (cut at the branch heads); set RELAIS_DRIVE_READS_WALL_SECS to raise the wall; time it by hand: time env RELAIS_DRIVE_READS_WALL_SECS=3600 relais programme drive p --dir <dir> --dry-run
  next: relais programme drive p
  ```

  `pass.log` gets `failed: ...`, the drive exits 1, and the next map runs, as
  for a timed-out probe. `read_parked` prints no "stranded tickets skipped this
  pass" for a cut.
- A cut in a later step's reads (`standing`, `driven_slugs`,
  `preview_without_plan`, `origin_project_mode`) takes that step's fallback
  for a git failure: stranded keys kept, other maps' branches wait, the hold
  judged as reported, the mode not rnd. A cut stranded read makes no event at
  all (a git failure there still applies the 24 h rule), and a cut pass is
  never drained. The pass finishes and settles, then fails with the same line
  naming the step, plus "the pass ran to its end, with fallbacks from that
  step on".
- One git call that reaches its own 30 s with budget left behaves as today.
- `RELAIS_DRIVE_READS_WALL_SECS` sets another wall, 1 to 86400. A bad value
  is named on stderr once per drive and 300 s is used, as `floor_or_default`
  does for `RELAIS_DISK_FLOOR_GIB`.

## Phases

One PR carries the three phases.

- [x] Phase 1 — a gate can hold a budget.
  `crates/greenlift-programme/src/programme/gitgate.rs`:
  `Gate::budgeted(&self, wall)` gives a new gate of the same limit (the passes
  of one drive run one after another, so permits need no sharing). `State`
  gains the time spent, when the gate last went from idle to busy, and the cut
  flag, all under its mutex. `wall(own)` gives the call's limit and whether the
  budget shortened it, or `None`, a cut, when nothing is left. `cut()` marks and
  `was_cut()` reads the flag.
  `crates/greenlift-programme/src/programme/load/git.rs`: `run_git_ended`
  asks for the wall under its permit, hands it to its closure, and marks the
  cut when the call ends `TimedOut` on a shortened wall. A cut is
  `ProgrammeError::OutOfTime` (`crates/greenlift-programme/src/programme/load.rs`),
  which `answered` passes on like `OutOfFiles`. The closures in
  `crates/greenlift-programme/src/programme/load/branches.rs`,
  `crates/greenlift-programme/src/programme/load/origins.rs` and
  `crates/greenlift-programme/src/programme/load/source.rs` take the wall;
  `origin_project_mode` reads its file through the gate.
  `crates/greenlift-programme/src/programme/load/fetch.rs`: the fetch does the
  same with its backstop.
- [x] Phase 2 — each pass reads through a budgeted gate.
  `crates/relais/src/cli/programme/drive/tick.rs` reads the wall once and makes
  one gate per target; `crates/relais/src/cli/programme/drive/prepare.rs`
  checks it after each setup read, before that read's own error;
  `crates/relais/src/cli/programme/drive/steps.rs` checks it at the end of
  `finish`, and `prepare.rs` when the map leaves early.
  New `crates/relais/src/cli/programme/drive/reads.rs`: the wall, its variable
  and the failure text. `crates/relais/src/cli/programme/drive/pass.rs`
  (`read_parked`) and `crates/relais/src/cli/programme/drive/intake.rs`
  (`driven_slugs` answers `None` after a cut, since a pause it could not read
  looks like a held map).
- [x] Phase 3 — tests, and the ticket's Resolution.
  Unit: a spent gate starts no process; a hung call on a shortened wall marks
  the cut with no later call; many short calls spend one budget; idle time is
  not counted; overlapping calls count once; a cut passes `answered`; a bad
  variable gives 300 s. End to end, in `crates/relais/tests/programme_drive.rs`:
  a fake `git` that `exec`s a sleep on map `p`'s `for-each-ref`, only when
  `RELAIS_DRIVE_PASS` is unset (not a probe) and `p`'s drive lock file exists
  (not the round's ordering reads), with `RELAIS_DRIVE_READS_WALL_SECS=10`
  and `drive --all` over `p` and `q`.
  `changes/pass-reads-have-one-deadline.md`,
  `claude-plugin/skills/programme/SKILL.md` (the wall, beside the other pass
  limits),
  `docs/programmes/fleet-orchestrator/t68-pass-reads-have-a-deadline.md`.

## Decision log

- 2026-12-25 — 300 s, the same as `PROBE_WALL` (decided-by: agent
  (ADR-0080)): the pass's own reads take a few seconds on
  `fleet-orchestrator`, and one number is easier to recognise in a log.
- 2026-12-25 — a later step's cut degrades, then fails the pass at its end:
  failing inside `run_events` would skip `settle`, and each step already has a
  safe answer for a git failure (backend; rust wanted the failure threaded up).
- 2026-12-25 — the budget sits in the gate, not at each call site: every git
  read of a load already goes through it, and a load that swallows a git
  failure cannot hide the cut.
- 2026-12-25 — carried from the panel into the Behaviour: a held event whose
  preview read was cut is neither run nor written, so the next pass judges it
  (backend); the hint drops `--no-fetch`, so it also times a cut fetch, and
  starts with `time env` (backend, tui); the failure names the later read
  that was cut (tui); `<dir>` is shell-quoted (unix).
- 2026-12-25 — implementation review, round 1: unix and tui asked for
  `--no-fetch` back in the hint; kept out, as the panel decided, since a
  fetch the budget cut is only reproduced with the fetch (decided-by: agent
  (ADR-0080)). The fetch resolves the git directory before it starts, so a
  fetch the budget cut still names its lock files; a map whose first read was
  cut finds its `pass.log` from the claim key, or from one git call outside
  the spent budget; a map that leaves early after a cut is `failed`, with no
  skip `reason`; a step's warning about a cut read, a cut fetch's included, is
  not printed, since the failure says it once.

## Verification

- Phase 1: a hung git under a 1 s budget ends in about 1 s and marks the cut;
  a spent gate starts no process (the closure's call count is 0).
- Phase 2: a later read that is cut leaves the stranded keys as they were, and
  the pass ends in the failure line after `settle`.
- Phase 3: in the end-to-end test stderr holds one failure line for `p` and no
  "skipped this pass", `q` launches, exit 1, in well under 30 s; it fails when
  the pass gets a gate with no budget. Run it 20 times with
  `scripts/under-load.sh`: no failure.
- One real dry-run pass of `fleet-orchestrator` with the built binary, on a
  copy of the state directory: the time of the pass and of its own git reads,
  recorded in the Resolution; the same pass with
  `RELAIS_DRIVE_READS_WALL_SECS=1` prints the failure line and exits 1.

Results, 2026-12-25: the unit tests pass (`programme::drive`: 129 on the
final tree; `greenlift-programme`: 842; its fetch and gate tests: 18); the
`programme_drive` integration tests pass (62, then 63 with the named-fetch
test, which also passed 10 of 10 runs under `scripts/under-load.sh 4`). The end-to-end test passed 20 of 20 runs
under `scripts/under-load.sh 4`, 18 to 23 s each; with the tick handing
each pass the unbudgeted gate instead, it failed (exit 0, not 1) after 63 s. The dry-run pass of
`fleet-orchestrator` took 23 s at load 10 to 19; with
`RELAIS_DRIVE_READS_WALL_SECS=1` it ended in 1.2 s with the failure line
(`cut at the map`) and exit 1.

## Implementation review

- Round 1, tree 7ea4e18c4d12: implementation-review (opus, 162k, 77 s),
  backend (103k, 88 s), lang:rust (89k, 48 s), unix (87k, 47 s), tui (89k,
  39 s) (sonnet): approve-with-changes each, no rework.
- Rounds 2 to 4 (deltas, after the rebase): every finding fixed; `--no-fetch`
  stays out of the hint (Decision log).
- Profiles with their briefs, tree 644163cff7c9: unix approve; backend,
  lang:rust, tui approve-with-changes, fixed but tui 1, 2, 4 (deliberate:
  the drive's own `next:` line, wall and step words).
- Delta, tree 4f8ec6c99470: lang:rust, backend approve; tui and
  implementation-review approve-with-changes, all fixed (a cut pass is
  never drained). Details in the reviews file.

## Outcome

Held 2026-12-25 after round 1, then resumed the same day: rebased on
`origin/main`, every review finding fixed or named deliberate, loaded runs and
the measure above recorded, the Resolution written in the ticket.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=05e7e799d507 -->
