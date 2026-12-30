---
status: done
branch: prog/follow-ups/nomad-cocoa-a-session-still-running-after-its-ticket-closed
repos: [relais]
adrs: [ADR-0027]
ticket: relais:follow-ups/nomad-cocoa-a-session-still-running-after-its-ticket-closed
plan-id: p-01MB2ZKF2PPYQG147W2NBD7CDQ
---
# A running session keeps its host place without a claim

## Review panel
👉 **Decide:** none — a programme ticket, landing on the map's approval.
📍 relais · 1 phase · 1 release · 1210 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Changed by review:** `watch` answers beside a bad record; every row carries the mark column; resumed sessions named as a gap.
**Verdicts:** 3 approve-with-changes, 1 approve; 6 carried; words 906 → 1210 (×1.34).
📄 Full reviews: [2026-12-30-count-live-unclaimed-sessions.reviews.md](2026-12-30-count-live-unclaimed-sessions.reviews.md)

## Picture

```
host count = live claims (as today)
           + launched sessions still running with no counted claim   <- new

launch record  pid lives?  .exit written?  claim counted?   adds
  A            yes         no              yes              0 (its claim)
  B            yes         no              no               1  <- topaz-dock
  C            no          -               -                0
  D (cluster)  -           -               -                0
```

Each launched session takes one place while its process lives: through its
claim when it has one, else through its launch record.

## Goal
On 2026-12-27 homelab's topaz-dock session ran on after its PR merged. Its
claim had not been refreshed since 20:50Z and was swept (`claims/log.jsonl`,
`sweep`), so the host count, which reads only claims, lost it: 6 sessions ran
against a cap of 5, and `watch --all` showed 5. After this change a launched
session takes a host place while its process lives, whatever its ticket's
status or its claim, and `watch` lists it with a mark.

## Non-goals
- No session is stopped, freed, resumed or relaunched because of this.
- No claim is refreshed or extended for a running session.
- Cluster actors stay out of the host count; event runs keep their own count.
- `programme holders` still lists claims only.
- A record with no pid (written before the spawn) adds nothing: its claim
  counts it.
- A session `watch` resumed runs under a new pid its record does not hold:
  only its claim counts it, as today.
- A hung session keeps its place until a person ends its process; the `watch`
  row and ADR-0027 say how to look at it.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour
- A record is *running* when it is not `cluster`, it has a pid, its `.exit`
  holds no status, and the pid is still that process (`pid_runs`: the start
  token, or 24 h without one).
- `Store::live_work_claims` and `live_work_claims_without` take the launches
  read from the records, `HostLaunches { in_cluster, running }`, in place of
  the set to leave out. They answer the claims counted today plus one for each
  running session that no counted claim names. A session with a tombstone or
  whose only claim is the left-out one counts while its process runs.
- `cluster_sessions` becomes `host_launches`: one read of the records gives
  both sets. The records are read before the claims, so a claim handed over
  between the two reads is not counted twice. Every caller gets it:
  `capacity` (so the drive), `relaunch`, a hand `launch` and `slots`.
- `host_launches` reads with `record::read_all`: a record that does not read is
  skipped and the others still count (today one bad record drops the whole
  set). The warning those commands print then names each skipped file and says
  its session is counted only through a claim, a cluster one's too. When the
  directory does not read, both sets are empty and the warning says so.
- `host full (5 of 5); see greenlift programme holders` becomes `… see
  greenlift programme watch --all`: `holders` cannot list such a session.
  `docs/cli.md` stops saying the count is the `ticket` rows of `holders`.
- A plain `programme watch` skips a record that does not read, names it on
  stderr, lists the rest and exits 0, so the command `host full` points to
  answers. With `--end-dead` or `--resume` it stops with exit 1, as today: an
  actor must never be judged `dead` and freed.
- `programme watch` lists each running session that no live `work` claim in
  the listed programmes names, as a `ticket` row of its record's programme
  with its ticket. `--all` includes a programme that has no claim left. The
  row's state comes from the record's running pid and the transcript's age:
  `silent` past the silent limit, else `alive`, tombstone or not. It does not
  go through `watch::judge`, which reads a session with no claim as `ended`.
  Its `pid` is the record's. It is not in the set the root pass skips.
- Such a row carries a mark. Text: every row gains a sixth field (seventh under
  `--all`), `-` on any other row, `ticket closed` when the ticket reads closed
  on origin's last fetched ref, else `no claim`. JSON: `"mark":
  "ticket_closed"` or `"no_claim"`, no key on any other row. `--help` says so.
- A plain listing adds one stderr line per marked row: `unclaimed <session>:
  pid <pid> still runs for <slug> <ticket> and takes a host place; look:
  ps -ww -o etime,command -p <pid>`, then how to end a hung one. An acting
  watch (the tick's, every minute) does not. The same line, led by `ended`,
  names a session with an end mark and a live claim that still runs, and a
  line says why a ticket could not be read.
- The ticket is read in the checkout whose claim key is the record's
  `repo_key`: the asked programme's own, else one of `orchestrator/repos.json`.
  When none is found or the read fails, the mark is `no claim`.
- `--end-dead`, `--resume` and the root pass act on the rows they act on
  today: a marked row is only listed.

## Phases
- [x] Phase 1 — the count, the `watch` rows, tests, docs, ADR-0027, release
  note, ticket Resolution:
  `crates/greenlift-programme/src/programme/launch/record.rs`,
  `crates/greenlift-programme/src/programme/claim/store.rs`,
  `crates/greenlift-programme/src/programme/claim.rs`,
  `crates/greenlift-programme/src/programme/capacity.rs`,
  `crates/greenlift-programme/src/programme/watch.rs`,
  `crates/greenlift-programme/src/programme/load/origins.rs`,
  `features/watch-host-slots.md`, `features/work-programme-tickets.md`,
  `crates/greenlift/src/cli/host_slots.rs`,
  `crates/greenlift/src/cli/slots/mod.rs`,
  `crates/greenlift/src/cli/mod.rs`,
  `crates/greenlift/src/cli/programme/capacity.rs`,
  `crates/greenlift/src/cli/programme/host_place.rs`,
  `crates/greenlift/src/cli/programme/drive/queue.rs`,
  `crates/greenlift/src/cli/programme/watch.rs`,
  `crates/greenlift/tests/programme_capacity.rs`,
  `crates/greenlift/tests/programme_launch.rs`,
  `crates/greenlift/tests/programme_relaunch.rs`,
  `crates/greenlift/tests/programme_watch.rs`,
  `crates/greenlift/tests/slots_once.rs`,
  `docs/cli.md`, `claude-plugin/skills/programme/SKILL.md`,
  `.adr/records/0027-a-running-session-keeps-its-place.md`,
  `.adr/records/HEADS.md`, `changes/count-live-unclaimed-sessions.md`,
  `docs/programmes/follow-ups/nomad-cocoa-a-session-still-running-after-its-ticket-closed.md`

## Decision log
- 2026-12-30 — Yes to both questions of the ticket: a place is the process's,
  not the claim's. The claim is a lease that expires while a long wait
  refreshes nothing; the pid and `.exit` are what the launch leaves behind.
  decided-by: agent (ADR-0080).
- 2026-12-30 — Refreshing the claim of a running session was rejected: it would
  keep a closed ticket held and change what `frontier` and the drive read.
  decided-by: agent (ADR-0080).
- 2026-12-30 — ADR-0027 replaces `programme.host-session-cap` of ADR-0025,
  which says the count is the live claims. decided-by: agent (ADR-0080).
- 2026-12-30 — relais run-663d568e1e907-1f00 wrote the change and ended
  `budget_exhausted` in its last check, the full suite, after fmt, clippy and
  the module checks passed. Its candidate was applied by hand, with three
  additions: the checkout of a ticket is looked up by its recorded name first,
  the `docs/cli.md` section moved out of the `slots` list, and
  `features/watch-host-slots.md` and `features/work-programme-tickets.md`.
- 2026-12-30 — After implementation review: the `ended` line, the reason a ticket
  was not read and the `kill` hint were added to Behaviour, and a programme whose
  claims do not read gets no marked row. decided-by: agent (ADR-0080).
- 2026-12-30 — The record was ADR-0026 until main landed another ADR-0026
  (`programme.ended-session-restart`); renumbered at the rebase, text unchanged.
- 2026-12-30 — The rebase on a main with new rule files asked for a full review
  again; the lines below replace the first session's rounds. One low finding is
  kept after the confirming Delta, which ends the rounds: the `checkout <path> …
  not read` warning no longer offers `--dir <its checkout>`. It is left for a
  follow-up ticket. decided-by: agent (ADR-0080).

## Verification
- Phase 1: a `capacity` test: ticket `t2` closed, no claim, a record whose pid
  is a live child and whose `.exit` is empty → `host.sessions` 1; with its claim
  too → still 1; with an exit status, or the child ended → 0; `cluster` → 0.
- Phase 1: a `slots --once` test on the same record → `ticket sessions: 1 of 3
  running`; a second, unreadable record → still 1, and stderr names the file.
- Phase 1: the running record with an expired claim on an open ticket → 1; with
  a tombstone → 1; its only claim the left-out one → 1.
- Phase 1: a `launch` test: a cap of 1 taken by such a session → exit 3,
  `host full (1 of 1); see greenlift programme watch --all`.
- Phase 1: `watch` tests: closed on origin → row ends `ticket closed`, JSON
  `mark` `ticket_closed`, state `alive` with no registry entry and with a
  tombstone; open → `no claim`; `--all` lists a programme with no claim, its
  ticket read through `orchestrator/repos.json`; a claimed row ends `-`; every
  row has the same field count.
- Phase 1: with one bad record, a plain `watch` exits 0, lists the running
  session and names the file; `--end-dead` exits 1 and frees nothing.
- The built binary's `programme watch --all` and `slots --once` on this host's
  real state → the sessions match the `claude -p` ticket processes `pgrep -fl`
  shows, resumed ones without a claim excepted.
- Clippy on both crates, `-D warnings`.

Observed, 2026-12-30:
- `cargo test -p greenlift --test programme_watch --test programme_capacity
  --test programme_launch --test programme_relaunch --test slots_once` → all
  pass, the new cases included (count 1 / 1 / 0 / 0; exit 3 naming `watch
  --all`; `ticket closed`, `no claim`, `silent`; bad record 0 against 1).
- `cargo test -p greenlift-programme --lib` → pass, with
  `a_running_session_takes_one_place_with_or_without_a_counted_claim`.
- Real state, built binary: `slots --once` → 4 of 5; the 4 `ticket` rows of
  `watch --all` are the 4 running `claude -p` ticket processes; every row has 7
  fields.
- The incident replayed on a copy of the real state with one running
  session's claim deleted: relais 0.125 counts 3, the built binary 4, and `watch
  --all` lists the session as `no claim`, or `ticket closed` with its record on
  a closed ticket.
- After the review fixes: `cargo clippy -p greenlift -p greenlift-programme
  --all-targets -- -D warnings` → clean; `programme_drive` 103 passed,
  `programme_capacity` 30, `programme_launch` 42, `programme_relaunch`,
  `programme_watch` and `slots_once` pass. One run of `programme_relaunch` from a
  detached shell failed its SIGINT test (exit 3 after the 60 s wait, which a
  shell that ignores SIGINT explains); in the foreground it passes.
- After the Delta's fixes: clippy on `greenlift` clean; `programme_watch` (the
  unreadable-claims test included) and `slots_once` pass.
- Rebased on origin/main (134e051bc1), clean: `greenlift-programme --lib` 955 passed;
  `programme_drive` 103, `programme_capacity`, `programme_launch`,
  `programme_relaunch`, `programme_watch` and `slots_once` pass.
- `cargo test --workspace --no-fail-fast`, detached: 6 failures, no other. Five are
  signal tests, which a detached shell that ignores SIGINT fails; each passes in
  the foreground. The sixth, `an_interrupted_worker_is_reconciled_by_resume_…`,
  reads the real home and fails when a Claude Code plugin refresh lands during
  its run (`home files changed` line); it passes otherwise, and this branch does
  not touch it.
- After the second rebase and the review fixes: `programme_watch` 39 passed (two
  new cases), `programme_drive` 108 (before the fixes), `programme_capacity`,
  `slots_once` and the `greenlift-programme` record and watch tests pass; clippy on
  both crates clean. Real state, built binary: `watch --all` lists 5 ticket pids,
  the 5 running `claude -p` ticket processes; `slots --once` → 5 of 5.

## Implementation review
implementation-review: approve-with-changes, Delta approve, confirming Delta approve-with-changes; `ended` line needs a claim, tested (171k, 109 s; 57k, 59 s; 52k, 45 s).
backend: approve-with-changes, three times; git's reason shown and tested, pruned record not said (97k, 115 s; 33k, 37 s; 14k, 14 s).
lang:rust: approve-with-changes, then approve; one silent-minutes function, `repos.json` warning on a listing only (75k, 51 s; 30k, 22 s).
unix: approve-with-changes, then approve; `--help` exit codes, `kill` tied to what `ps` shows (72k, 73 s; 26k, 24 s).
tui: approve-with-changes, three times; `ps` in backticks, warning wording, docs (72k, 66 s; 25k, 22 s; 18k, 14 s).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=9568401cbb0d -->
