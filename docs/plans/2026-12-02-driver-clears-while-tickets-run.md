---
status: done
branch: prog/drive-only/t11-driver-clears-anywhere
repos: [relais]
adrs: [ADR-0092]
ticket: relais:drive-only/t11-driver-clears-anywhere
plan-id: p-01M8TWEANEX2G95X796FMD0D50
---
# Driver clears while tickets run

## Review panel

👉 **Decide:** none — approve if launch records plus a `wait` verb let a driver clear mid-drive and the next one adopt.
📍 relais · 2 phases · next: Phase 1. Panel: architect, backend, lang:rust, po, tui, unix (sonnet); codex: not run (ticket agent).
**Changed by review:** record written before the handover and after the spawn; prune never drops an open ticket's report; `unrecorded` claims listed.
**Verdicts:** round 2: 6 approve-with-changes; 13 carried; words 1331 → 1651 (×1.24); remove 0, merge 0. Ledger record failed (nested transcripts).
📄 Full reviews: [2026-12-02-driver-clears-while-tickets-run.reviews.md](2026-12-02-driver-clears-while-tickets-run.reviews.md)

## Picture

```
 driver A, context past 200k          driver B, after the relay's /clear
 ---------------------------          ----------------------------------
 launch t1 --> session U1 --+         launches p --prune
 launch t2 --> session U2 --+           t1 U1 running, t2 U2 running,
 launch t3 --> session U3 --+           t3 U3 running
 TaskStop the 3 launch      |         frontier: t4 ready; claims hold t1-t3
   calls; sessions go on    |         capacity 3 - 3 = 0: start nothing
 safe to /clear; next:      |         wait p t1, t2, t3 (background)
   resume relais p drive:   |           U1 ends: DONE <PR>, exit 0
   t1,t2,t3,t4              |         capacity 1: claim t4, launch t4
 no Handoff PR              +-- each Ui: launches/<Ui>.json (result)
                                and launches/<Ui>.launch.json (record)
```

Driver B finds driver A's sessions from their launch records and fills
the slot t1 frees.

## Goal

A driver whose tickets run as independent sessions clears when its own
context passes a bound, with sessions still running and no Handoff pull
request. The next driver finds the running sessions from what the launcher
wrote, waits on them as if it had launched them, claims none twice, and
starts the next ready ticket when a slot frees. The wave boundary and the
200k "start no agent" rule leave the programme skill.

## Non-goals

- Liveness of any claim session, transcript age and freeing dead claims:
  t20 (`relais programme watch`), which reads the record written here.
- Resuming a dead driver (t22), and the slot cap's source (t12).
- greenbelay (its follow-ups t16 Stop-hook check included): the driver
  stops its own calls before the clear line, so nothing changes there.
- Relaunching a ticket whose session died: it is listed as held (ADR-0092).

## Code review

- relais: backend, lang:rust, unix, tui, architect

## Behaviour

**A launch leaves a record.** `relais programme launch` writes
`<state dir>/launches/<session>.launch.json` (0600, written to a temp file
in that directory and renamed, so a kill never leaves half a record) twice:
before the claim is handed over, with `pid` null, and again straight after
the spawn, with the pid, before the launcher waits. Fields: `repo`,
`repo_key`, `slug`, `ticket`, `session`, `driver`, `pid`, `started` (the
process start-time token, absent when unreadable), `launched_at` (unix
seconds). The result stays in `launches/<session>.json`. A record that
cannot be written is one stderr warning naming the path and the cause and
saying the session will not be listed by `relais programme launches`; the
launch goes on, its claim holding the ticket. `Running` gains `pid()`, so a
pod launcher can answer `None`.

**`relais programme launches <slug> [--dir <d>] [--json] [--prune]`**
lists this programme's launches, newest per ticket, matched by `repo_key`
and `slug`, and then every live `work` claim of the programme held by a
session with no record. Each row is in one state:

- `running`: no result object in its result file, and the recorded pid is
  still the process that started at `started`. With no `started` token, the
  pid is alive and `launched_at` is under 24 hours old. With no pid (a
  record written before the spawn, or a pod), the session still holds the
  ticket's claim;
- `done <PR>` / `held <reason>`: the result file's report, read as
  `launch` reads it;
- `ended`: no report, with why: the result's problem when Claude Code
  printed a result ("no DONE or HELD line", "the result is an error"); else
  `ended at <time> (SessionEnd ran)` when `ended/<session>` exists; else
  `gone with no result; its claim is still held` or `gone with no result`;
- `unrecorded`: a live claim with no record; never launched again.

Whether a ticket is open is read from the map as `frontier` reads it (the
ref, after a fetch unless `--no-fetch`). Text: one line per row,
`<id>\t<session>\t<state>\t<detail>`, tab, newline and CR in the detail
replaced by a space; `--json` one array of `{ticket, session, driver,
state, report, reason, pid, launched_at, claim_held}`. Exit 0; with none,
`[]` with `--json`, else `no launches for <slug>` on stderr. `--prune`
prints the listing first, then deletes the record and the result of every
launch that is not `running` and whose ticket is no longer open, and of an
`ended` one whose result file is older than 7 days; a `done` or `held`
report of an open ticket is never pruned. It says `pruned <n> launches:
<ids>` on stderr (`pruned 0 launches` too), and a file already gone is not
an error. Without `--prune` nothing is deleted.

**`relais programme wait <slug> <id> [--dir <d>] [--json]`** takes the
ticket's newest launch and polls its record and result every 200 ms,
saying `still running: <id> <session> (<n> min)` on stderr every 5
minutes, until it is no longer `running` by the rule above; a result
object ends the wait even when the pid is alive. It then prints what
`launch` prints for that end, `--json` the same object, through one
end-of-session function in `programme/launch.rs` that both commands call.
Exits: 0 a report; 4 ended without one (the last lines and `claude
--resume <id>`); 1 lost sight (the record or result cannot be read); 2
usage; 10 no launch record for the ticket, with `no launch record for <id>
in <slug>; run: relais programme launches <slug>` on stderr. A
killed `wait` releases nothing. A session already ended prints at once.
After the end, a claim the session still holds is released, as `launch`
does; a claim SessionEnd already deleted is not an error. It claims and
starts nothing.

**The programme skill** (Drive a programme), lands rebased on t06 (#696):

- Step 0 also runs `relais programme launches <slug> --dir <dir> --json
  --prune`. Every `running` launch is this driver's from now on: it counts
  against capacity and gets one background `relais programme wait` call. A
  `done`/`held`/`ended` row is folded as a launch's end would be (ended →
  held, with its reason and `claude --resume <id>`). An `unrecorded` row
  counts against capacity and is listed as held: `unrecorded, claim held`.
- Step 5 (resume) becomes adoption: running sessions are waited on, never
  claimed or launched again; an open ticket with a `prog/` branch, no live
  claim, no running launch and no merged PR is listed as held, with its
  branch, never restarted unseen (ADR-0092). One whose branch holds a size
  handoff in its ticket's `## Handoff` is claimed and launched again: the
  new session continues from that handoff.
- Step 6 (the wave boundary) becomes **Clear at the bound**: when the
  driver's context passes 200k tokens, at the next status line, it stops
  each of its own `launch` and `wait` background calls with `TaskStop`
  (the sessions run on and keep their claims; a call left running would end
  during the relay's countdown, start a turn and disarm the relay), waits
  until it is 2 minutes old, and ends with
  ``safe to /clear; next: `resume <repo> <slug> drive: <running and ready ids>` ``.
  It writes no Handoff and opens no pull request for that clear. The map's
  Handoff is written only when the drive stops (step 7).
- The "nothing in flight" wave rule and "stop starting sessions once the
  context passes 200k" are removed. The bound is the clear's only trigger.

## Phases

- [x] Phase 1 — launch record, `launches`, `wait`, pruning, tests:
  `crates/relais/src/programme/launch.rs`,
  `crates/relais/src/programme/launch/claude_code.rs`,
  `crates/relais/src/programme/launch/record.rs`,
  `crates/relais/src/programme/claim/store.rs`,
  `crates/relais/src/cli/programme/launch.rs`,
  `crates/relais/src/cli/programme/launches.rs`,
  `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`,
  `crates/relais/tests/programme_launch.rs`,
  `crates/relais/tests/programme_clear.rs`
- [x] Phase 2 — the skill and the ticket, rebased onto t06 (#696):
  `claude-plugin/skills/programme/SKILL.md`,
  `crates/relais/src/install/mod.rs`,
  `docs/programmes/drive-only/t11-driver-clears-anywhere.md`,
  `changes/driver-clears-while-tickets-run.md`

## Decision log

- 2026-12-02 — The bound is 200k tokens of the driver's context: drivers
  already estimate it (ADR-0080), it is half the 400k size boundary, and
  t15 measured clears at 69k to 174k.
- 2026-12-02 — A clear writes no Handoff PR: launch records, claims and
  `prog/` branches carry the state, and ticket PRs land the ticket files
  t10 kept the Handoff for.
- 2026-12-02 — The driver stops its wait calls before the clear line,
  because greenbelay's clear-relay disarms on `turn-started`
  (`plugin/clear-relay/hooks/register.ts`), and a background call ending in
  the countdown starts a turn. Killing a launch call is safe (t05's
  killed-launcher test).
- 2026-12-02 — New verbs `launches` and `wait`, not `adopt`, because
  `relais programme adopt` already takes over handoff claims.
- 2026-12-02 — `launches` deletes only with `--prune`, like `relais prune`.
- 2026-12-02 — Carried from round 2, built: `unrecorded` leaves out the
  calling driver's own claims (`--driver`, else the environment); a record
  written before the spawn keeps the launcher's pid; the 24 h no-token case
  has a unit test. (The 2-minute grace first built here was replaced at
  the implementation review: see the no-pid entry below.) One driver per programme is assumed (ADR-0092): a second
  caller would count running sessions twice, and claims nothing.
- 2026-12-02 — Measured: `TaskStop` on a background `relais programme
  launch` call killed the session too, although t05 starts it in its own
  process group: TaskStop kills the call's whole process tree. The
  Decision above ("killing a launch call is safe") held only for a kill of
  the launcher alone. Fixed in the launcher on Unix: a short-lived `sh`
  starts the session in the background and exits, so the session is
  reparented to init; a subshell waits for it and writes its exit status
  to `launches/<session>.exit`, its stderr goes to `<session>.err`, and a
  missing program still fails the start. The clear test now kills the
  launcher's whole tree, and a real `TaskStop` probe left the session
  running.
- 2026-12-02 — Implementation review, superseding Behaviour in three
  places. (1) A record with no pid is not judged by its claim: it is
  `running` while its launcher runs or while a process has the session id
  in its arguments (`pgrep -f -- <session>`, which finds `claude -p
  --session-id` and its waiting shell). A failure to ask reads as running.
  So a session whose pid was never recorded never has its claim released
  by `wait`. The cost: a person's own `claude --resume <id>` keeps it
  `running`, and a host without `pgrep` keeps every no-pid record
  `running`. No pod launcher exists yet to answer `None`. (2) The
  record-write warning says `relais programme launches` "may not list"
  the session or its pid. (3) `wait` gives up after 8 h, a work claim's
  hold, with exit 1 and `next:` lines; exit 1 also covers a result file
  that exists but cannot be read.
- 2026-12-02 — CI on Windows: there is no `pgrep`, so "cannot ask reads
  as running" kept every no-pid record `running` and the argv test failed.
  The probe is now Unix-only, and off Unix a no-pid record is judged by
  its launcher alone. Off Unix the launcher waits on its own child and
  records its pid right after the spawn, unless that rewrite fails. The
  narrow case accepted: the rewrite fails and then the launcher alone is
  killed, after which `wait` reads the session as gone and may release a
  live claim. Returning "running" instead would hold every such record to
  the 8 h bound. Reviewers (implementation-review, unix, architect) rated
  it medium or low.
- 2026-12-02 — Left as follow-ups after the review Delta (low or medium, no
  correctness gap): moving the `pgrep` probe into `greenlift_core::procs`;
  a warning when `pgrep` cannot run; CLI tests for the 8 h bound, the
  `--prune` exit 1, an explicit bad `--driver` and the 24 h cap in the
  launcher; wording of the skipped-record and failed-prune lines.
- 2026-12-02 — The shared end-of-session function (`print_end`, the claim
  release) lives in `cli/programme/launch.rs`, beside the printing it
  owns, and `wait` calls it; `programme/launch/record.rs` holds the pure
  judgement. Same intent as the plan, one module over.

## Verification

- Phase 1: the fake-launcher test `programme_clear.rs`: driver A claims
  and launches t1 to t3 (the fake blocks on a per-ticket gate file), then
  its three launch processes are killed (the clear) → `launches --json`
  lists three `running`; `claim t1` under driver B exits 3; `wait t1` in
  the background; the t1 gate opens → `wait` prints `DONE` and exits 0;
  `claim t4` under B exits 0 and `launch t4` runs; a second `claim t2`
  exits 3 → as expected; `a_driver_clears_with_three_running_and_the_next_one_adopts_them` passes, the launchers killed with their whole tree
- Phase 1: the launcher is killed right after the spawn → the record has
  the pid, `launches --json` lists `running`, `claim` of that ticket by
  driver B exits 3 → as expected (same test); a real `TaskStop` on a
  probe launch first killed the session (fixed by the detach), then left
  it running with `launches` showing `running`
- Phase 1: unit and binary tests for `wait` exits 1 and 10, a record that
  cannot be written, a pid now owned by another process (`ended`), no pid
  but the session id in a live process's argv (`running`), no pid and no
  such process (`ended`), an `unrecorded` claim, a foreign, newer or
  broken record (skipped and said), the 7-day prune by mtime, a `done`
  report of an open ticket kept by `--prune`, and the text and `--json`
  output → all pass in `programme_clear.rs` (7) and `programme_launch.rs`
  (8), and the `record` unit tests (11 on Unix; 10 on Windows, where the
  argv test is gated off); 10 is the exit, 1 when
  `launches/` is unreadable, the warning names the path
- Phase 1: `launches --prune` after t1's ticket is closed deletes its
  record and result, keeps t2's and t3's → t1's 4 files gone, t2's
  kept, `pruned 1 launches: t1` on stderr
- Phase 1: an ended session with no result and a live claim lists as
  `ended` with `gone with no result; its claim is still held`; `wait` on it
  exits 4 and releases the claim → as expected; driver B then claims t1
- Phase 2: the skill phrase test in `install::` asserts "Clear at the
  bound" and `relais programme launches <slug> --dir <dir> --json --prune`
  are in the skill, and "nothing in flight" and "start no agent" are not
  → `the_programme_skill_drives_an_approved_map_to_its_end` passes (167
  `install::`/`programme::` unit tests)
- Relay log: not producible inside a ticket session; the Resolution gives
  the steps for the next real drive (t13) → not run: a headless ticket
  session has no clear-relay; steps in the Resolution

## Implementation review

- implementation-review (opus): round 1 approve-with-changes, 4 blocking and 1 high fixed (bounded wait, value-returning `settle`, names, unreadable result); Delta approve-with-changes, plan text updated; 124k+67k tok, 10 min+1.5 min.
- backend (sonnet): round 1 high fixed (a pid-less record is judged by argv, so `wait` never frees a live claim); Delta approve; 75k+35k tok.
- lang:rust, unix (sonnet): Delta approve and approve-with-changes; lows (a `pgrep` warning, exit 1 shared by timeout and read error) deliberate, as follow-ups.
- architect, tui (sonnet): Delta approve-with-changes; medium (`pgrep` into `procs`) and wording lows deliberate, as follow-ups in the Decision log.
- Windows CI fix (85265aae1, argv probe Unix-only): implementation-review approve-with-changes (52k tok); medium recorded in the Decision log; tui approve; unix, architect approve-with-changes (lows, the same window, deliberate).

## Outcome

Shipped: the launch record, `relais programme launches` and `relais programme wait`, the launcher detaching the session from `TaskStop`'s tree, and the skill's "Clear at the bound" with adoption at step 0. Not proved here: a live clear through the clear-relay (a headless ticket session has none); t13 observes it on a real drive. Surprise: `TaskStop` kills a call's whole process tree, own process group or not, which would have made the clear step kill every running ticket.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=8f2546abffa2 -->
