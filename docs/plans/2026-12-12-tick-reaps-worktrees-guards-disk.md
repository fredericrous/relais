---
status: active
branch: prog/fleet-orchestrator/t42-tick-cleans-worktrees-and-guards-disk
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t42-tick-cleans-worktrees-and-guards-disk
plan-id: p-01M9MN6WFYDENH89NVQ0Z5M01J
---
# The tick reaps worktrees and guards the disk

## Review panel

👉 **Decide:** none — approve if content-on-origin plus clean tree and no process is enough to delete a closed ticket's worktree.
📍 relais · 5 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex: not installed.
**Changed by review:** lsof exit 1 reads as none; probe timeouts, re-check and a reap lock; setsid sweep with pid and start time.
**Verdicts:** 4 approve-with-changes → 2 approve, 2 resolved; 7 carried; words 1618 → 2217 (×1.37, safety fixes, agent-decided in a drive); remove 0, merge 0.
📄 Full reviews: [2026-12-12-tick-reaps-worktrees-guards-disk.reviews.md](2026-12-12-tick-reaps-worktrees-guards-disk.reviews.md)

## Picture

```
drive pass
  read launches
  reap: closed ticket's prog/ worktree, clean, on origin, no process
        -> removing.jsonl, removed.jsonl (shared with sweep.py)
  disk under floor? yes: start nothing, run no event model run
                    no:  frontier, launch, events, as today
tick
  low and no episode file: page disk_low once
  stamp >= 1 h (10 min when low): start sweep.py --apply, detached
```

The picture shows one drive pass and one tick: the reap step runs in every
pass, the floor only decides whether the pass starts anything, and the tick
pages and starts the hand sweep.

## Goal

Every ticket session makes a worktree, and a Rust one builds its own
`target/`, often 1 to 2.5 GB. Nothing removes them, so on 2026-12-12 the
disk filled (ENOSPC). After this change the tick removes a closed ticket's
worktree once its work is on origin. About once an hour it starts the hand
sweep for what that misses. Below a free-space floor it starts nothing,
pages once and triggers the sweep.

## Non-goals

- No port of `~/.claude/skills/worktree-sweep/sweep.py` (2,238 lines). The
  hourly sweep runs that script.
- No edit to `sweep.py` or its `MIN_IDLE_HOURS`. The script is not in this
  repository (ticket `repos = ["relais"]`). The Resolution answers whether
  its gate should change, and a follow-up is filed.
- No process stop of our own. The fold-time removal writes sweep.py's
  `removed.jsonl` line, so the next hourly `sweep.py --apply` stops what
  still runs from the removed path, as it does for its own removals.
- Worktrees of a multi-repo ticket in a repository other than the map's
  are left to the hourly sweep.
- ENOSPC launches: making a launch that failed on a full disk keep its
  attempt (t36's shape) is filed as a follow-up, not built here. The floor
  stops launches before the disk is full.

## Code review

- relais: backend, lang:rust, unix, architect (tui left out: no screen, one report line per worktree)

## Behaviour

### 1. Fold-time removal (each drive pass, and `relais programme reap`)

The step runs in `steps()` after `read_launches` (it needs the running set), and only in a pass that is not skipped (stopped, paused, or a map not approved or standing); completed maps are reaped by `relais programme reap --all`, which the tick also runs once an hour.

For each ticket of the programme that reads **closed** and has no running
launch, the pass lists `git worktree list --porcelain` in the map's
repository. It takes each linked worktree (never the main one) whose branch
is exactly `refs/heads/prog/<slug>/<id>`. That worktree is removed only when
every gate below passes; otherwise it is kept and the reason is logged.

| Gate | Keeps it (reason) |
|---|---|
| not locked, no `.no-sweep` file, path exists | `locked`, `opted out (.no-sweep)`, `prunable` |
| its own `.git` file and top level (sweep's `owns_toplevel`) | `not its own top level` |
| `git status --porcelain --untracked-files=all` is empty | `dirty: N change(s)` |
| `git fetch origin` in the repository succeeds | `UNKNOWN: fetch failed` |
| HEAD is an ancestor of `origin/<base>`, or the existing `branch_is_merged` check (`load.rs`, merge-tree content; needs git 2.38, a failure is UNKNOWN) shows a squash merge | `HEAD <sha> not on origin/<base>` (unpushed or unmerged work) |
| no process has its cwd inside the path (`lsof -a -d cwd -Fpn`, one call a pass; exit 1 with empty stdout means none found) | `in use by pid N`; a spawn error, a timeout, or exit above 1 (or exit 1 with stderr) is `UNKNOWN: lsof failed` |

- Every probe (fetch, status, merge-tree, lsof) has a timeout (fetch 60 s, others 20 s); a timeout is UNKNOWN. `git worktree remove` has none, as in sweep.py.
- Just before each removal the pass re-runs the status and cwd checks for that worktree.
- One reap at a time: `<state>/orchestrator/reap.lock` (non-blocking flock); a held lock skips the step with `reap busy`. While the hourly sweep's pid is alive, the step keeps every worktree with `sweep running`.
- At most 5 removals a pass, and none after a signal; the rest are reported `deferred`. The fetch runs only when a closed ticket has a candidate worktree. The step runs every pass, with no stamp.
- These are sweep.py's content gate and local gates. Two of its gates are
  dropped, as the ticket asks:
  - `MIN_IDLE_HOURS` guards a task that has just started. A closed ticket
    with no running launch has ended.
  - The release-tag gate is about deployment, not about losing work.
- A closed ticket's work merged on GitHub or Forgejo alike. That is the
  "PR reads merged" condition, proven offline by content, so no forge call
  can answer wrongly. An UNKNOWN (fetch or lsof failed) never removes.
- A `HELD` ticket is open, so its worktree is kept for the relaunch.
- Removal follows sweep.py's protocol, in its files under
  `~/.claude/worktree-sweep/`:
  1. A `removing.jsonl` attempt line (`path`, `primary`, `head`, `time`).
  2. A `removed.jsonl` line (`path`, `primary`, `time`, plus `branch`,
     `ticket`, `by: "relais"`). sweep.py ignores extra keys.
  3. `watchman watch-del <path>` (failure ignored, as sweep.py does at
     :170), then `git worktree remove <path>`, never `--force`.
  4. On a failed or interrupted git, a `cleared` line in `removing.jsonl` and a warning. Every jsonl line is one O_APPEND write, as sweep.py's. The order stays sweep.py's (removed line before git), so sweep.py's process stop knows the path; it acts only on a recorded path that no longer exists.
- The pass report says `removed <branch> <GiB>` then the path on an indented line, or
  `kept <branch>: <reason>` then the path indented (no line wider than 80 columns
  except a path). Sizes are human (`1.8 GiB`) and come from `greenlift_core::disk::tree_bytes`
  before removal. The last line is always `reap: N removed (X GiB freed), M kept`.
  `--json` prints one object per worktree with raw bytes. `--dry-run` says `would remove …` and writes nothing.
- `relais programme reap [<slug> --dir <d> | --all] [--dry-run] [--json]`
  runs this step alone, with no claim, launch or model run. It prints the
  total bytes freed. Streams: the `removed`, `kept` and `would` lines (or one JSON document under `--json`) go to stdout; warnings go to stderr. Exit 0 means the pass ran, whatever was kept. Exit 1 means a removal failed or a gate read UNKNOWN. Exit 2 means usage. EPIPE ends the command quietly.

### 2. The hourly sweep

- After its drive, `relais programme tick` (not under `--dry-run`) starts
  `python3 <script> --apply` when either holds:
  - `<state>/orchestrator/sweep.stamp` is older than 3,600 s, or missing;
  - the disk is under the floor, and the stamp is older than 600 s.
- On the same hourly stamp the tick runs the reap step over every map
  (`reap --all`, in process), so a done or paused map's closed tickets
  are reaped too.
- `<script>` is `$RELAIS_SWEEP_SCRIPT`, else
  `~/.claude/skills/worktree-sweep/sweep.py`.
- It starts **detached**: the tick does not wait. It runs from `$HOME`,
  with stdout and stderr appended to `<state>/orchestrator/sweep.log` and
  the environment inherited (`SWEEP_FORGEJO_*` included).
- A sweep that crashes is retried at the next due time (the stamp is not rolled back).
- The stamp is written before the spawn. The child gets stdin `/dev/null` and its own session (setsid), so a SIGINT or SIGTERM to the tick does not reach it. The tick writes `<state>/orchestrator/sweep.pid` (pid plus process start time) by temp file and rename. A pid counts as alive only when its start time matches; then the start is skipped.
- A missing script or python is one line on stderr naming the path and
  `RELAIS_SWEEP_SCRIPT`. It is not a tick failure. The disk-low report
  names `sweep.log`.
- Its removals land in the same `removed.jsonl` and `sweep.log` as the
  hand sweep's, since it is the hand sweep.

### 3. The disk floor

- The floor defaults to 20 GiB. `RELAIS_DISK_FLOOR_GIB` (a positive
  integer) sets it; a bad value is a refusal: `RELAIS_DISK_FLOOR_GIB must be a positive integer (GiB), got "<value>"`, exit 2 in `drive` and `reap`. The tick prints it on stderr and uses 20 GiB, so a typo never stops the guard.
- Free space is the minimum `f_bavail` over the volumes of the state
  directory and the map's repository. It is read through
  `greenlift_core::disk::DiskProbe`, so tests stub it. An unmeasurable disk
  reads as not low.
- In a drive pass under the floor:
  - The pass still reads the launches (it releases ended claims) and runs
    step 1's removal.
  - It reads no frontier, claims and launches nothing, and runs no event
    model run. Events are not consumed, so they run once space is back.
  - Its report reads
    `disk low: <free> free under the <floor> floor on <mount>; starting nothing; see 'relais programme reap --all --dry-run'`,
    on stderr, with no colour.
    `--dry-run` prints the same line.
- The tick passes `resume: false` to its watch while the disk is low. It
  still ends dead sessions and frees their claims, but resumes none.
- **Page once per episode.** When the tick sees low and
  `<state>/orchestrator/disk-low.json` is absent, it does two things:
  - it writes that file by temp file and rename (as it does `sweep.stamp`);
  - it appends one `events.jsonl` line:
    `{"at","kind":"disk_low","mount","free_bytes","floor_bytes"}`.

  When the tick sees the disk above the floor plus 1 GiB and the file
  present, it removes the file and the next episode pages again; the margin
  keeps a disk hovering at the floor from paging every tick.
- `notify::page_of` gains a `disk_low` arm, identity `disk_low <at>`, with
  this text:

  ```
  DISK LOW <mount> - <free> free, floor <floor>
  The tick starts nothing and sweeps worktrees; it resumes on its own once space is back.
  Free space, or run: relais programme reap --all
  ```

  The digest counts it among the other kinds.

## Phases

- [x] Phase 1 — disk floor:
  - `crates/relais/src/programme/disk_floor.rs` (new): floor parse, the
    low check over a probe, the episode file;
  - `crates/relais/src/programme/mod.rs`;
  - `crates/relais/src/cli/programme/drive.rs`: pass gate, tick watch
    resume, episode page;
  - `crates/relais/src/programme/notify.rs`: `disk_low` arm.
- [x] Phase 2 — fold-time reap:
  - `crates/relais/src/programme/reap.rs` (new): worktree list parse, the
    gates, the jsonl lines, the removal over an injectable git and lsof
    runner, held by `Pass` as a new field beside `relais` so pass tests
    stub it;
  - `crates/relais/src/cli/programme/drive.rs`: a reap step in `steps()`;
  - `crates/relais/src/cli/programme/reap.rs` (new) and
    `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`:
    the `reap` subcommand.
- [x] Phase 3 — hourly sweep:
  - `crates/relais/src/programme/sweep_spawn.rs` (new): stamp, pid and the
    due decision, pure;
  - `crates/relais/src/cli/programme/drive.rs`: the spawn from
    `tick_command`.
- [x] Phase 4 — docs and notes:
  - `claude-plugin/skills/programme/SKILL.md`: one bullet in "Drive a
    programme";
  - `changes/t42-tick-reaps-worktrees.md`;
  - the ticket's Resolution in
    `docs/programmes/fleet-orchestrator/t42-tick-cleans-worktrees-and-guards-disk.md`.
- [ ] Phase 5 — the measured first run (named here because it deletes
  worktrees): after the merge, run the built binary's
  `relais programme reap --all --dry-run`, then `relais programme reap --all`
  for real. Record the bytes freed and the kept reasons in the Resolution,
  in a follow-up docs PR to
  `docs/programmes/fleet-orchestrator/t42-tick-cleans-worktrees-and-guards-disk.md`.
  It removes only worktrees that pass every gate
  above.

## Verification

- Unit tests, `cargo test -p relais` filtered on the new modules:
  - a merged (HEAD on origin/main) clean worktree of a closed ticket is
    removed, and its `removed.jsonl` and `removing.jsonl` lines are written;
  - each of these keeps the worktree: a fetch failure (UNKNOWN), a dirty
    tree, an untracked file, an unpushed commit, a process in it, an lsof
    failure, a lock, `.no-sweep`, an open (held) ticket, a running launch;
  - a squash-merged branch (content on base) is removed;
  - `--dry-run` writes nothing.
  The git cases run on real temp repositories (origin bare repo + clone +
  worktree), not mocks.
- The floor:
  - a stub probe under the floor makes a pass launch nothing and run no
    event, with the `disk low` line;
  - above the floor it does not;
  - the episode file pages once, and the page clears and pages again on the
    next episode;
  - `page_of` renders `disk_low`.
- A removal git refuses writes a `cleared` line and keeps the worktree.
- A line written by reap loads in the real `sweep.py` without error.
- Two ticks under the floor append one `disk_low` event.
- A `removed.jsonl` line written by reap parses in sweep.py's `read_removed` (run when python3 and the script are present, else skipped with a line).
- The spawn: a fake script proves the stamp, the log append, and that the tick returns before the script ends.
- The sweep spawn decision: due at 3,600 s, at 600 s when low, not while
  the pid is alive, and a missing script is a skip.
- A piloted run:
  - `RELAIS_DISK_FLOOR_GIB=10000 relais programme tick --dry-run` (the built
    binary) prints the `disk low` line, launches nothing and lists `would remove` lines;
  - `relais programme reap --all --dry-run` lists would-remove and kept
    lines against the real worktrees.
- Before the push, `cargo clippy` and the greengate pre-commit gate.

## Outcome

Phases 1 to 4 are implemented and verified below; phase 5 (the measured first run) follows the merge, in a docs PR.

| Check | Input → expected → actual |
|---|---|
| merged clean worktree | real temp repos, HEAD on origin/main → removed, both jsonl lines written → observed (`programme::reap` tests) |
| squash-merged branch | same content under another sha → removed → observed |
| keeps | unpushed commit, dirty, untracked, fetch failure, lsof process / failure / failure at the last look, `.no-sweep`, locked, held lock, sweep running, signal → worktree kept → observed |
| refused removal | git refuses → `cleared` line, worktree kept → observed |
| dry run | `would remove`, nothing written → observed |
| sweep.py reads our line | python3 `read_removed` on the written file → parses → observed |
| floor | stub probe under floor → pass reads launches only, `disk low` line; above → frontier read (`under_the_floor_…` test); two ticks → one `disk_low` event, new episode pages again → observed |
| `page_of` | `disk_low` renders → observed |
| spawn | fake script: log appended, returns before the script ends, pid file alive, second start is `Running`; stamp written even with no script → observed |
| piloted | `RELAIS_DISK_FLOOR_GIB=100000 relais programme tick --dry-run` printed `disk low: 10.3 GiB free under the 100000.0 GiB floor on /; starting nothing` for every map and a `would remove` for one real worktree; `RELAIS_DISK_FLOOR_GIB=abc relais programme reap --all` → exit 2 naming the variable → observed |

## Implementation review

- implementation-review: round 1 approve-with-changes (lsof failure swallowed at the last look, uncommented discards, flag/out parameters, catch-all arms, unbounded commands, names, bad-floor tick, stamp order), all fixed; Delta approve-with-changes (weak names, two discards), fixed; last Delta approve (tree d7025931); about 6 min each.
- backend, lang:rust, unix, architect: round 1 approve-with-changes, fixed; last Delta approve for all four on tree d7025931.
- `deliberate:` String probe errors (small module, no caller matches kinds); a string UNKNOWN note behind `Reaped::note_is_unknown` (typed note is a follow-up); `Entry::lines` in `programme/reap.rs`; `script()` and `RELAIS_PROGRAMME_ROOT` reads in the library; two `reap` module names; `LAUNCHES_WALL` 120 s; the anonymous `(probe, floor)` tuple.

## Decision log

- 2026-12-12: content gate offline instead of a forge lookup. A closed
  ticket means its closure merged; content on `origin/<base>` is the proof
  that nothing is lost, and it cannot misread a forge timeout.
- 2026-12-12: the floor is measured live each pass, with no stop file. A
  stop file would block hand launches and be lifted by
  `relais orchestrator start`, which is the person's switch, not the disk's.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=6b101b69c8cb -->
