---
status: done
branch: feat/main-red-guard
repos: [relais]
adrs: []
plan-id: p-01MA52A99ZGX255SWWKE6W8PXV
---
# Main is red guard for the drive

## Review panel

👉 **Decide:** none — approve if holding launches (not merges) on a 2-run red main is worth the wait.
📍 relais · 5 phases · 2 releases · next: Phase 1 (judge tests). Panel: architect, backend, rust, po, tui, unix (sonnet-5-5); codex: not installed.
**Changed by review:** event runs follow ADR-0111 (rnd merges through red); one repair per red via `<repo>:<since>:<n>` key and atomic marker; timed `gh`, read-only dry run.
📄 Full reviews: [2026-12-18-main-red-guard.reviews.md](2026-12-18-main-red-guard.reviews.md)
**Verdicts:** round 2: 2 approve, 4 approve-with-changes; 2 blockers fixed; 14 carried; words 2675 → 3402 (×1.27); remove 1 (mode split, later reversed), merge 0.

## Picture

```
 ready ticket --> guard_main_red: main CI of each repo it touches?
                      |
       green/suspect/unknown ------------------> start_ready --> launch
                      |
                 red (2 runs) --+-- repairs_main ticket --> launch first
                      |         |
                      |         `-- other ticket --> held back, said once
                      |
                      `-- no repair yet --> one MainRed event --> ticket
                                             (next-id, docs PR)

 HELD wait: main red event --> re-run on the first green pass --> relaunch
```

A ready ticket used to launch onto a red main and end HELD; after this plan
the guard holds it back, files one repair ticket, and lets it through on
green.

## Context

On 2026-12-17/18, 9 of 35 follow-ups launches ended HELD with a green PR
because main was red, not their change. Six of them were windows, from t48's
unix-only `reclaim.rs`; the others were f148, f150 (macOS) and f213 (ticket
ids). Nothing filed a repair, and the drive kept launching. Main's runs:
windows failed 11 consecutive push runs (about 4.5 h); a lone windows
failure on a8f4aef was a flake; six runs read `failure` only from a
`cancelled` macOS job with 0 steps.

## Goal

The pass holds back launches onto a confirmed red main and says why once per
state change. It gets one repair ticket filed and lets it through. It lifts
by itself on green, and events held for "main red" run again. A kill switch
and a `machine.toml` key turn it off.

## Non-goals

- No GitHub Actions workflow file changes. The red/green judgement reads the
  jobs API, so CI needs nothing new.
- No Forgejo CI reading. Repositories on `git.daddyshome.fr` read as
  `unknown` and fail open, with one warning per state change. This is filed as
  a follow-up ticket.
- No `gh run rerun` or any other write to GitHub. The guard only reads.
- No paging of `main_red` through the notifier: the event line is written and
  paging is a follow-up ticket. No general held-entry re-arm verb either; f221
  stays open for that. This plan only re-runs `HELD wait: main red` answers.
- Capacity (`relais programme capacity`) stays host-wide. The guard is a
  per-ticket filter in the pass, not a capacity input.

## Code review

- relais: backend, lang:rust, unix (tui left out: no screen; the only new output is one-line text in the existing pass and `list` output)

## Behaviour

### Red, defined per job (never from the run conclusion)

For each repository, the guard reads push-event runs on the default branch
with `status=completed` only, so an in-progress run is ignored and the last
completed run counts. It groups them by workflow and judges each job of the
newest completed run, using the latest attempt (`filter=latest`):

- **failed**: conclusion `failure` with at least one step run.
  `cancelled`, `skipped`, `neutral`, `success`, `timed_out`, and a job with 0
  steps (a runner never acquired) are not failures.
- **red**: the job failed in the newest completed run AND in the previous
  completed run of the same workflow. A failure on a re-run attempt
  (`run_attempt >= 2`) counts as a second failure: the attempt before it
  failed too, which is why it was re-run.
- **suspect**: the job failed in the newest run only. The guard does not
  block and files nothing. It says
  `main suspect: <job> failed once on <sha9>` once. Justification:
  a8f4aef's lone windows failure would have stopped every launch for no
  reason, while the real break failed 11 runs in a row and is caught at the
  second.
- **red since**: the oldest sha in the job's unbroken failure streak, found by
  walking back up to 10 completed runs of the workflow, only when the job
  turns red. It is kept in the state file, so it stays stable while the job
  stays red. The repair ticket's identity depends on it.
- A repository is red when any job is red. Its line is
  `main red since <sha9>: <job>, <job>`, with the oldest since and the job
  names sorted.

### Where it reads, and how fast

- The new module `crates/greenlift-programme/src/programme/main_ci.rs` holds
  the pure judgement: `judge(runs) -> Verdict { Green | Suspect | Red |
  Unknown(reason) }`, with no I/O.
- A `CiSource` trait does the I/O; the trait lives in `main_ci.rs`, and the real implementation (`GhCiSource`) lives in the `relais` crate, not in greenlift-programme. It calls
  `gh api repos/<owner>/<repo>/actions/runs?branch=<default>&event=push&status=completed&per_page=20`
  and `.../runs/<id>/jobs?filter=latest`, each under a 10 s timeout enforced
  by spawn, `try_wait` polling and `kill` (`Command::output` cannot time
  out). Each `gh` child runs with stdin from `/dev/null`,
  `GH_PROMPT_DISABLED=1` and `NO_COLOR=1`, is killed on timeout and on the
  pass's SIGINT or SIGTERM, and its stderr goes into `Unknown(reason)`. The
  walk-back runs only when a job first turns red.
  `<owner>/<repo>` is parsed from `git remote get-url origin`, github.com only.
  The default branch is read as in `load.rs` (`origin/HEAD`, else `main`).
- The result is cached per repository in
  `<state>/orchestrator/main-ci/<repo_key>.json`, shared by every map and
  pass, with a 5 min TTL, so the tick's reads stay short (t52, t53). Cost: 1 runs list + up to 10 jobs reads on a red-since walk-back + 2 for judging = about 13 calls per refresh, 156/h per repo at a 5 min TTL, against 5000/h. Jobs JSON is cached per run id, as a completed run never changes. Cache files are written by temp file plus rename. A busy or
  unreadable cache refreshes; a refresh that fails keeps nothing stale beyond
  its TTL.
- **Fail open.** No `gh`, no auth, no network, a non-GitHub remote, a timeout
  or unparsable JSON all give `Unknown(reason)`. Each warning carries a hint, such as `run gh auth login` or `gh not installed`. A non-GitHub remote is an `info` line, not a warning. Launches proceed, and one
  `main CI unread for <repo>: <reason>` warning goes to stderr and
  `pass.log`, once per state change, never silently.

### The guard in the pass (`crates/relais/src/cli/programme/drive.rs`)

- A new step, `Pass::guard_main_red`, runs in `steps` after `read_frontier` and
  before `start_ready`, so it also covers the bump phase.
  - For each ready ticket, it takes `loaded.repos_of(ticket)`, resolves each
    name to `<root>/<name>` (as `load.rs` does), and reads that repository's
    verdict.
  - A ready ticket that touches a red repository and is not a repair ticket is
    removed from `ready` and counted in `held_back_red`.
  - Repair tickets are sorted to the front of `ready`.
- **Repair ticket mark.** The new optional ticket key `repairs_main = true`
  is added to the known keys in `parse.rs` and to `Ticket` in `model.rs`,
  following `invariant`. A ticket with it passes the guard for every
  repository it touches.
- **Dry run only reads.** Under `--dry-run` the guard writes no marker, event, `.filed` file or log line, and queues no `MainRed`. It prints `would file repair ticket for <repo>` and the summary. A test asserts the state directory is unchanged.
- **Report once per state change.** A marker file in the programme's state
  directory, `main_red`, holds the key `<repo> <since> <jobs>`, as
  `note_tripwire` does.
  - On a change, the pass appends `{"kind":"main_red", "repo", "since",
    "jobs", "programme"}` to `events.jsonl`, writes one `pass.log` line, and
    prints the line on stderr.
  - On green, it appends `main_green` and drops the marker.
  - Each pass's summary reads
    `idle: main red since <sha9> (<n> jobs); repair <id|#PR|queued>` when the
    guard held back every ready ticket, with one job per indented line under
    it, so no line passes 80 columns. When it held back only some, the
    summary adds `held back <n> for main red: <ids>`. That is the same
    `Report::summary` path as the kill switch and the pause, so
    `relais programme drive` and `--dry-run` say why.
  - A held-back pass is not an error: it exits 0, the summary stays on
    stdout, and every guard warning goes to stderr only.
- **`relais programme list`** prints `  main red since <sha9>: <jobs>` (two
  spaces, no tab) beside `paused:`, read from the cache only (no network),
  and `main: unread` when no cache exists. JSON key `main_red`:
  `{"state": "red|suspect|green|unknown", "since": …, "jobs": […]}`.

### One repair ticket, filed idempotently

When a repository turns red, the pass first looks for an existing repair, in
order. It starts no event when any of these holds:

1. The repo-level marker `<state>/orchestrator/main-ci/<repo_key>.filed`
   already names this `<since>` with state `queued`, `filed` or `reused`.
   It is claimed exclusively (written to a temp file, then `link`ed into
   place, which fails when it exists), so two maps or two passes of the
   same repository never both file, and a signal never leaves a partial
   marker; an empty or unparsable marker reads as absent.
2. An open ticket in that repository's `docs/programmes/follow-ups/` on
   `origin/main` names a red job and the since sha9.
3. An open PR (`gh pr list --state open --limit 1000 --json number,title,body,files`)
   whose title or body names a red job and the since sha9.

When 2 or 3 finds one, the marker is written with what was found, which is
reused (`main_red repair: reused <id|#PR>`).

Otherwise the pass that won the marker queues one event of the new kind
`EventKind::MainRed`, keyed `main_red:<repo>:<since>:<n>`, where `n` counts
the earlier `MainRed` runs for that since that ended other than `DONE` (0
first), so a retry after a cleared marker is a new key. Jobs are not in the
key or the marker, so a job set that grows or shrinks during one red never
files a second repair. A present key in the store starts nothing, so this is
idempotent inside one map too.

- The marker is cleared when its event ends anything but `DONE` (failed,
  given up, `HELD`), so a later pass claims it again, and on `main_green`.
  `Unknown` never clears or re-creates `main_red` or `.filed`: only a
  confirmed green or suspect does, so a `gh` outage never re-files.
- A red older than 6 h writes one `main_red_stuck` line to stderr,
  `pass.log` and `events.jsonl`, and the guard keeps holding.

- It runs on the small model and counts toward the existing per-pass and
  per-day caps.
- Its brief (`brief(...)` in greenlift-programme `drive.rs`) says:
  1. Fetch, then repeat checks 2 and 3. A match answers `DONE reused <ref>`.
  2. Otherwise take the id from `relais programme next-id --dir <follow-ups
     dir>`.
  3. Write a `task`/`afk` ticket with `repairs_main = true`, `repos =
     [<repo>]`, the job names, the since sha9 and the failing run URL in the
     body, and `## Look at` and `## Answer looks like`.
  4. Land it as a docs PR. Docs-only PRs skip the test matrix ("which
     platforms this run tests"), as #1157 did during the windows break, so it
     merges while main is red.
- **`relais programme next-id --dir <map dir>`** is a new small verb. It
  prints the next free `<letters><digits>` id: one more than the highest id
  among the ticket files on `origin/<default>` (after a fetch) AND the ticket
  files that open PRs add under that directory (`gh pr list --state open --limit 1000 --json files`).
  stdout carries only the id and a newline. Exit codes, listed in `--help`:
  0 id printed; 2 usage (missing or bad `--dir`); 3 `gh` or the fetch
  cannot answer, nothing on stdout and on stderr
  `next-id: gh cannot list PRs (<reason>); run gh auth status, then retry`.
  On exit 3 the brief says to end `HELD wait: next-id`. This closes the f217 to f221 collision class
  (parallel filers numbering from main alone).

### Lifting, and held tickets re-armed

- On green, or suspect, the guard lets everything through, and the next pass
  resumes. Nothing needs a person.
- **Event runs see the guard.** While the ticket's repository is red, a
  `held` or `ended` event's brief carries the line
  `main is red since <sha9>: <jobs> (relais guard)`, then the mode's
  instruction from the Project mode section below.
- `hold_class` already reads `HELD wait: …` as `Wait`. A new
  `drive::waits_on_main_red(answer)` recognises `wait: main red`.
  `Pass::decide` treats such an entry as due when its ticket's repositories
  read green or suspect, not on the backoff. It is not due while they read
  red or unknown; unknown falls back to the usual backoff, so a dead `gh`
  never parks it for good. Its re-runs do not count toward `WAIT_RERUNS_MAX`
  and it does not page while red. On green, the next pass re-runs the event,
  and the event run relaunches the ticket on its branch (f210's relaunch).

### Project mode (ADR-0111, `ci.red-rnd-main-is-fixed-forward`)

The guard gates launches and event relaunches, never a merge, so it does not
contradict the rule that in `rnd` "nothing blocks the merge". Event runs
follow the repository's mode, read by a one-line `set mode` parse of its
`greengate.conf` on `origin/<default>` (no line: `rnd`; unreadable:
`maintenance`, as ADR-0111 reads it):

- `rnd` (relais): the held-event brief says a PR red only on main's red jobs
  merges, and the inbox gets `red main since <sha9>: <jobs>`; the run
  relaunches the ticket so its session merges, never `HELD wait: main red`.
- any other mode: `HELD wait: main red`, re-run on green.

Teaching `rnd` ticket sessions to merge through a red main on their own is a
follow-up ticket, filed in Phase 5.

### Kill switch and key

- `RELAIS_MAIN_RED_GUARD=off` (also `0`/`false`) is the kill switch, read
  through an injectable `env` closure as `disk_floor.rs` does.
- `machine.toml` gets a new `[drive] main_red_guard = true` (default on) in
  `MachineSettings` (`crates/greenlift-policy/src/policy/machine.rs`). Precedence:
  env, then `machine.toml`, then on; no flag. Env values are case-insensitive
  and an empty value counts as unset.
- An unrecognised env value warns once, names the accepted values, and leaves the guard on.
- Off: the guard reads nothing and blocks nothing. The pass says
  `main-red guard off (<env|machine.toml>)` once per state change, by the
  same marker mechanism.
- `relais install`'s env listing names the variable.

## Phases

- [x] Phase 1 — Failing tests first, then the judgement and the source:
  `crates/greenlift-programme/src/programme/main_ci.rs`,
  `crates/greenlift-programme/src/programme/mod.rs`. Tests:
  - a failed job on two consecutive runs is red, with since = streak start;
  - a cancelled-only run (macOS, 0 steps) is green;
  - a single failure is suspect, not red;
  - a failure on a re-run attempt (`run_attempt >= 2`) is red;
  - in-progress runs are ignored (the source asks for completed; the judge
    drops anything else);
  - unreadable JSON, or a source error, is `Unknown`;
  - recorded `gh` JSON of runs 50151965297 and 50294031023 parses into
    `RunJobs { id, attempt, sha, jobs: [{ name, conclusion, steps }] }`,
    with a null `conclusion` and an empty `steps` read as not failed.
- [x] Phase 2 — Ticket key and kill switch (an older relais reports
  `repairs_main` as an unknown key and drops that one ticket, not the map;
  the tick and the filing run use the same binary, so this ships as one
  release):
  `crates/greenlift-programme/src/programme/parse.rs`,
  `crates/greenlift-programme/src/programme/model.rs`,
  `crates/greenlift-policy/src/policy/machine.rs`,
  `crates/relais/src/install/mod.rs`. Tests: `repairs_main` is read and
  type-checked; env off beats `machine.toml` on; the default is on.
- [x] Phase 3 — The guard in the pass, failing tests first, with a fake
  `CiSource` beside the fake `Relais`: `crates/relais/src/cli/programme/drive.rs`,
  `crates/relais/src/cli/programme/ci_gh.rs` (`GhCiSource`, the timed child),
  `crates/greenlift-programme/src/programme/main_ci.rs` (cache, markers),
  `crates/greenlift-programme/src/programme/drive.rs` (`EventKind::MainRed`,
  brief lines, `waits_on_main_red`). Tests:
  - a red job on main blocks the launch;
  - a cancelled-only run does not;
  - after N=3 passes on the same red, exactly one `MainRed` event is queued
    and one `main_red` line is appended;
  - an existing repair ticket in the follow-ups map, or an open PR naming the
    job and sha, is reused and no event is queued;
  - green main lifts the guard: the next pass launches and appends
    `main_green`;
  - the `repairs_main` ticket launches while red;
  - an unreadable CI status (source error) fails open: the launch happens and
    one warning is logged;
  - a `HELD wait: main red` entry is not due while red and is due on the
    first green pass;
  - the guard off launches onto red;
  - `--dry-run` writes no marker, event or cache file;
  - `Pass::decide` consults the verdict and bypasses `wait_due` for a
    `HELD wait: main red` entry: its re-run does not increment `waits`, and
    it does not page while red;
  - a `MainRed` event that ends `HELD` clears the marker, and the next red
    pass queues it again (still one event at a time);
  - a red that turns `Unknown` keeps both markers and queues nothing;
  - the summary reads `idle: main red since <sha9> (1 jobs); repair queued`;
  - a `gh` shim that sleeps 30 s is killed at 10 s and gives `Unknown`.
- [x] Phase 4 — The `list` suffix, plus `next-id` as an independent slice that may ship separately (it fixes the f217-f221 collisions, not red main):
  `crates/relais/src/cli/mod.rs`, `crates/relais/src/cli/programme.rs`,
  `crates/relais/src/cli/programme/next_id.rs`,
  `crates/relais/tests/it/programme_cli.rs`. Tests:
  - the highest id across main and the PR files plus one (fake `gh` on PATH);
  - `gh` absent exits 3;
  - `list` shows the suffix from a seeded cache.
- [x] Phase 5 — Docs and release note: `claude-plugin/skills/programme/SKILL.md`
  (the Drive section gains a "main is red" bullet, plus `next-id` and
  `repairs_main` under the files and the ticket protocol),
  `changes/main-red-guard.md` (`amont changelog new`). Follow-up tickets go in
  `docs/programmes/follow-ups/`: Forgejo CI reading, paging `main_red`
  through the notifier, and the gh jobs read limited to one workflow if the
  cost shows, and `rnd` ticket sessions merging through a red main
  (ADR-0111). They are numbered with the new `next-id`. The release note
  says an older relais rejects a `machine.toml` holding `[drive]`
  (`deny_unknown_fields`).

## Decision log

- 2026-12-18 — Red is a failed job on two consecutive completed main runs (or
  a failed re-run attempt), not one. a8f4aef's lone windows flake would
  otherwise have stopped the whole fleet, and the real break (11 runs) is
  still caught at the second run.
- 2026-12-18 — The repair ticket is filed by an event model run, not by Rust
  writing a file. A ticket must land on main through a PR, and event runs
  already own worktrees, PRs and caps. Rust owns the idempotency (repo
  marker, ticket and PR search, event key). The model owns the writing.
- 2026-12-18 — Fail open on every unreadable CI, with one warning per state
  change. A guard that blocks on a missing `gh` would stop the fleet on a
  laptop without auth.
- 2026-12-18 — Event runs follow the mode (panel round 2): `rnd` merges
  through main's red jobs, as ADR-0111 requires; other modes wait for green.
  A single wait path would have blocked merges in `rnd`.
- 2026-12-18 — Launches are held in both modes, as asked. In `rnd`, a
  session launched onto a red main gets a PR that is red on the same job, and
  six sessions held there. Holding the launch costs one wait for the repair;
  it blocks no merge, so ADR-0111 holds. The repair ticket stands in for the
  rule's inbox line.
- 2026-12-18 — `next-id` is a verb, not brief prose. The f217 to f221
  collisions came from models numbering from main alone. A verb that also
  reads open PRs' files makes it mechanical.
- 2026-12-18 — `install/mod.rs` has no env listing (it only asserts skill
  phrases), so Phase 2 names `RELAIS_MAIN_RED_GUARD=off` in the
  `programme drive` help, and Phase 5 adds it to the skill and its phrase
  test.

## Measure and rollback

- Target: 0 launches HELD solely for a red main over 14 days (baseline: 9
  of 35 on 2026-12-17/18; f148, f150, f180, f184, f191, f195, f197, f206,
  f213), and exactly 1 repair ticket per red.
- Roll back (`RELAIS_MAIN_RED_GUARD=off`) after two false reds in 14 days
  (red, then green with no repair merged). A hold past 6 h writes
  `main_red_stuck`, which is read before anything is rolled back.
- The agent judges, on request: count `main_red`, `main_red_stuck` and
  `main_green` in `events.jsonl`, and HELD launches naming main.

## Verification

- Phase 1 to 4: `cargo test -p greenlift-programme main_ci`, `cargo test -p
  relais drive` and `programme_cli` → the named tests above pass, and each
  failed before its code.
- Piloted: with a temporary `gh` shim on `PATH` that replays the recorded jobs
  JSON of runs 50151965297 and the run before it (windows failed twice), run
  `relais programme drive follow-ups --dry-run`. The expected result is
  `idle: main red since <sha9> (1 jobs); repair queued`, then
  `test (windows-latest)` on its own line, no `would launch`, and an
  unchanged state directory.
  Then with a shim that replays 50294031023 (macOS cancelled only), the
  expected result is that `would launch` lines appear.
- Piloted live (read-only): `relais programme drive follow-ups --dry-run`
  against the real GitHub. Main is green now apart from a cancelled macOS job,
  so the guard reads green and the pass proceeds.
- Piloted: `relais programme next-id --dir docs/programmes/follow-ups` prints
  `f224`, or higher if an open PR holds f224.
- Piloted: `RELAIS_MAIN_RED_GUARD=off` with the red shim → launches are listed
  and `main-red guard off (env)` is said once.

### Results (2026-12-19, worktree binary)

- Tests: `cargo test -p greenlift-programme` and `cargo test -p relais --bin
  relais` pass (after the review fixes: main_ci 26, main_red 25, ci_gh 10
  tests among them); `--test it programme` and `--test programme_next_id`
  pass; workspace clippy `-D warnings` clean.
- Tests first: the relais workers wrote each phase's tests in the same run
  as its code, so no test was watched failing before its code. This is
  recorded rather than claimed.
- Red shim (input: runs 50051335996 and 50043086753, windows failed on both;
  50151965297's previous run failed another job, so it was not used) →
  expected all ready tickets held → actual: stderr
  `relais: follow-ups: relais: main red since b78884687: test (windows-latest)`,
  `would file repair ticket for relais`, `pass: 0 launched, 3 events, 0 held;
  held back 34 for main red: f215-…, …`, exit 0, 4 `gh` calls, no
  `main-ci/` cache written. The `idle:` form did not show because 3 done
  events were pending, so the partial form applied.
- Green shim (50294031023, macOS cancelled with 0 steps) → `would launch
  f215…`, `would launch f216…` (capacity 2).
- Live read-only dry run against GitHub (main green, 3 runs `success`) →
  the same two `would launch` lines.
- `RELAIS_MAIN_RED_GUARD=off` with the red shim → `main-red guard off (env)`
  and both launches.
- `relais programme next-id --dir docs/programmes/follow-ups` → `f256`
  (highest on main f255; no open PR adds a higher follow-ups id), used to
  number the follow-ups f256 to f260.
- `relais programme list` → `main: unread` on the 34 approved or standing
  maps (no cache yet), nothing on done or proposed maps (fixed during the
  check: they showed `main: unread` too).

## Implementation review

- Verdict: approve-with-changes after round 2 (implementation-review on Opus; backend, lang:rust approve, unix on Sonnet).
- Round 1 fixed: red since survives an unknown read, gh killed on interrupt, stale and failed repair markers, enums for flags.
- Round 2 fixed by hand: exhaustive `EventKind` matches, `red_key` rename, next-id installs the deferred signal handler, a comment placement.
- CI on the PR found two misses, both fixed: the `ci_gh` shim tests were not gated to unix (windows build), and the next-id test found the runner's own `gh`.
- Deliberate, filed as tickets: typed `CiError` across `CiSource` (f261, also covers caching an interrupted read); feature-map entries (f262).
- Tests were written with their code by relais workers, not watched failing first; counts are in Results above.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=923e4a2693db -->
