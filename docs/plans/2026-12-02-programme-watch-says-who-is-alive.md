---
status: done
branch: prog/drive-only/t20-programme-watch
repos: [relais]
adrs: [ADR-0092, ADR-0088, ADR-0039]
ticket: relais:drive-only/t20-programme-watch
plan-id: p-01M8VFQDQ4HDTM709P49KEW546
---
# Programme watch says who is alive

## Review panel

👉 **Decide:** none — approve if host registry plus argv plus transcript age tell dead from alive without freeing a live claim.
📍 relais · 2 phases · next: Phase 1. Panel: architect, backend, lang:rust, po, tui, unix (sonnet); codex: not run (ticket agent).
**Changed by review:** a registry naming nobody frees only with a stale transcript and a non-empty registry; evidence re-read before each free; exit codes and stderr lines fixed.
**Verdicts:** round 2: 3 approve, 3 approve-with-changes; 5 carried; words 1533 → 1920 (×1.25); remove 0, merge 0.
📄 Full reviews: [2026-12-02-programme-watch-says-who-is-alive.reviews.md](2026-12-02-programme-watch-says-who-is-alive.reviews.md)

## Picture

```
 claims/<key>/<slug>/*.toml   ~/.claude/sessions/*.json   pgrep -f <uuid>
  holder S (from D)           {sessionId, pid}            (-p --session-id)
        |                              |                         |
        v                              +-----------+-------------+
  rows: S ticket, D driver                         v
        |                       process: alive / gone / no answer
        |  claims/ended/<S>                        |
        v        |        projects/*/<S>.jsonl (+ subagents) mtime
  relais programme watch <slug> --json <-----------+
    [{session, role, state, silent_min, tickets, pid}]
    state: alive | silent | dead | ended | unknown
    --end-dead: node::end_session(S) for `dead` rows only
```

One command joins claims and host process evidence into a state per
session.

## Goal

A driver at its refill, and later t22's launchd watcher, can ask one
command which sessions of a programme are alive: `relais programme watch
<slug> --json` lists every session holding a ticket's `work` claim and the
driver that handed it, each `alive`, `silent`, `dead`, `ended` or
`unknown`. `--end-dead` frees a dead session's claims at once instead of
after the claim's 8 h hold (t17).

## Non-goals

- The skill reading `watch` at each refill: t21. Resuming a dead driver and
  the launchd job: t22. Any kill: `silent` acts on nothing.
- t11's launch records, `launches` and `wait`: `watch` reads no file under
  `launches/` and does not change t11's functions
  (`record::liveness`, `session_in_argv`, the launch path helpers).
- A greenbelay query for a session's liveness: a follow-up (Decision log).
- Windows: the argv probe and the host registry are read on Unix; elsewhere
  every row without a tombstone or a result is `unknown`.

## Code review

- relais: backend, lang:rust, unix, architect (tui left out: one line per row, no interactive surface)

## Behaviour

**`relais programme watch <slug> [--dir <d>] [--json] [--end-dead]`**,
read-only without `--end-dead`. The programme is found as `claim` finds it
(no fetch), and its claims are read without the lock.

**Rows.** One per session:

- every session that holds a live `work` claim of the programme. Its role
  is `ticket` when that claim came `from` another session (the launcher's
  handover, a handoff takeover), else `driver` (the driver claimed it
  itself). A session holding both kinds of claim is `driver`;
- the newest `from` session of those claims, by `claimed_at`, when it holds
  nothing itself: role `driver`. Older `from` sessions are not listed: one
  driver per programme (ADR-0092), and a driver that cleared would
  otherwise be listed as dead beside the one that replaced it.

Each row carries `tickets`, the ids it holds (sorted, `[]` for a driver
that holds none), and `pid`, `null` when the host registry names none.
Every key is always present. `--json` is the contract t21 and t22 read;
`state` may gain values; a reader treats a new one as `unknown`.

**Process evidence**, read once per session:

- the host registry, `$CLAUDE_CONFIG_DIR/sessions` else
  `~/.claude/sessions`: only `*.json` files are opened (never `*.key`),
  each parsed with `peerProtocol` 1. Several files may name one session (a
  `kill -9` left one, a `claude --resume` wrote another): any of them with
  a live pid (`procs::alive`) is a live process; files naming it whose
  pids are all gone are a killed one. The registry "names it nowhere" only
  when the directory listed and every `*.json` in it parsed with
  `peerProtocol` 1; a file that does not, which might have named it, makes
  the answer no evidence;
- argv: `pgrep -f -- <uuid>` exit 0 is a live process (`claude -p
  --session-id <uuid>`, `claude --resume <uuid>`); exit 1 is none; any
  other answer, a `pgrep` over 2 s (killed), or no `pgrep`, is no
  evidence.

argv and transcripts are probed only for a canonical 8-4-4-4-12 hex
session id; any other id gets registry evidence only, and no path or
pattern is built from it. A pid reused by another process, or another
command line holding the uuid (an editor, a `tail`), reads as alive: the
safe direction (a false `alive` delays a free; a false `dead` frees a
live claim).

**State**, first match wins:

1. `ended`: `claims/ended/<session>` exists (SessionEnd ran with a lock
   busy, so its claims are still on disk until the next locked write);
2. `alive` or `silent`: a live process by either source, or the session's
   claim on this programme was claimed or refreshed under 2 minutes ago
   (the launcher hands the claim over before `claude` starts). Then the
   transcript age decides: the newest mtime of
   `$CLAUDE_CONFIG_DIR/projects/*/<uuid>.jsonl` and
   `projects/*/<uuid>/subagents/*.jsonl`; over 30 minutes is `silent`,
   else `alive` (also `alive` when no transcript is found);
3. with no live process, `pgrep` exit 1 and the registry answered:
   - `dead` when files name the session and all their pids are gone (a
     `kill -9`), whatever the role;
   - `dead` when the registry names it nowhere, at least one file in it
     parsed (an empty or foreign registry proves nothing), it holds a
     claim here (a clean end, SIGTERM or `/clear` would have run
     SessionEnd and freed it), and its transcript is absent or over 30
     minutes old: after SIGHUP the file was gone while the process
     lingered, and an interactive driver has no uuid in its argv. A
     fresher transcript is `unknown`;
   - `ended` when the registry names it nowhere and it holds no claim (a
     `from`-only driver: it exited or cleared);
4. `unknown`: anything else (registry unreadable, a file that does not
   parse with `peerProtocol` 1, `pgrep` could not answer, not Unix).

`silent_min` is the transcript's age in whole minutes, for every state,
`null` when no transcript is found.

**Output.** Text: one line per row,
`<session>\t<role>\t<state>\t<silent_min or ->\t<tickets, comma-joined or ->`,
tabs, newlines and CRs in a field replaced by a space; no header, `-` is
empty, no colour and no progress. Scripts read `--json`: one array of
`{session, role, state, silent_min, tickets, pid}`, rows ordered drivers
first, then by session. None: `[]` with `--json`, else `no sessions hold
a work claim in <slug>` on stderr. Exit 0 when a
listing was produced, whatever the states (read them from the output);
1 when the programme cannot be read or an `--end-dead` free failed; 2 on
usage, an unknown slug included, as `claim` answers it.

**`--end-dead`**: the listing printed first is its preview; there is no
prompt. For each `dead` row (never `unknown`, `silent`, `alive` or
`ended`), the session's evidence, claims and tombstone are read again just
before its free; a row no longer `dead` is `skipped <session>: now
<state>` on stderr, not a failure. Each free is one `node::end_session` call, as the
SessionEnd hook makes (shared claims, then `Store::end_session_once`):
`freed <session>: <n> claims`, or `failed <session>: <reason>; retry:
relais programme watch <slug> --end-dead`, or, with a lock busy, `lock
busy: <session> marked ended; its claims go at the next locked write`.
These stderr lines are the audit trail t22 keeps. Any failure: exit 1.

## Phases

- [x] Phase 1 — the watch module, the command and tests: `crates/relais/src/programme/watch.rs`, `crates/relais/src/programme/mod.rs`, `crates/relais/src/programme/claim/store.rs`, `crates/relais/src/cli/programme/watch.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`, `crates/relais/tests/programme_watch.rs`
- [x] Phase 2 — the ticket's Resolution and the release note: `docs/programmes/drive-only/t20-programme-watch.md`, `changes/programme-watch.md`

## Decision log

- 2026-12-02 — Process evidence from Claude Code's session registry
  (`~/.claude/sessions/<pid>.json`), because the driver is an interactive
  `claude` with no uuid in its argv and nothing in relais records its pid.
  Measured today on 2.1.334: a `claude -p --session-id` session writes
  its file at start and deletes it on a clean exit and on SIGTERM; `kill -9`
  leaves it with a gone pid. ADR-0088 allows reading a host store when the
  host publishes no query, under its four limits, which the Behaviour
  follows (read only, `peerProtocol` 1, unreadable is `unknown`, no
  `*.key`).
- 2026-12-02 — `unknown` is a fifth state beside t17's four, because
  ADR-0088 forbids turning an unreadable store into `gone`, and t22 will
  run `--end-dead` unattended every 60 s: only `dead` is ever freed.
- 2026-12-02 — relais judges its own claim holders' liveness rather than
  ask greenbelay (ADR-0093 places greenlift above greenbelay, so it could),
  because greenbelay publishes no per-uuid liveness query (`owner show`
  answers for a worktree or a greenbelay ticket claim). ADR-0039: the
  registry reading duplicates greenbelay's `host_session` in another tool;
  the follow-up is one shared probe (with t11's `pgrep` one) in
  `greenlift_core::procs`, or a greenbelay query relais calls.
- 2026-12-02 — A claim claimed or refreshed under 2 minutes ago is never
  `dead`: between the launcher's handover and the spawn no process names
  the session, and without t11's records `watch` cannot see the launcher.
- 2026-12-02 — The transcript age counts subagents' transcripts: the
  driver's main `.jsonl` was 9 min old while its subagents wrote.
- 2026-12-02 — `/clear` mints a new session id in the same process: a
  transcript opens with the `SessionStart:clear` hooks and the registry
  file then names the new id (greenbelay's `host_session` calls this
  `Cleared`). So a registry that names a session nowhere is not proof it
  was killed: a clean exit, SIGTERM and `/clear` all leave no file naming
  it; only `kill -9` leaves one with a gone pid. A claim holder named
  nowhere is still `dead` (a clean end would have freed its claims); a
  driver that holds nothing and is named nowhere is `ended`.
- 2026-12-02 — The registry reading is a deliberate deviation from
  ADR-0093 and ADR-0039 until the shared probe exists; the follow-up is
  filed as a dated `task` ticket in `docs/programmes/follow-ups/` at the
  close, with a second one measuring `--end-dead` (claims freed and then
  re-taken by the same session within 10 minutes): t22 runs
  `--end-dead` unattended only while it is 0.
- 2026-12-02 — `Store::ended_at` is t11's function: rebased onto t11 when
  it merges first, it is called unchanged; otherwise it is added here byte
  for byte as t11 wrote it, so the rebase resolves to t11's.
- 2026-12-02 — Carried from round 2, built: the `/clear` entry above holds
  under State's guards (a stale or absent transcript, a non-empty
  registry); a holder named nowhere with a non-uuid id is `unknown`, never
  `dead` (po); a `--end-dead` on a busy lock and a hung `pgrep` have tests;
  Phase 2 also wrote the follow-ups
  `docs/programmes/follow-ups/f65-one-session-liveness-probe.md` and
  `docs/programmes/follow-ups/f66-end-dead-retaken-claims.md`. Left
  untested: a free that fails (exit 1): no fixture makes `end_session`
  fail short of a read-only store, which the busy-lock path stands near.
- 2026-12-02 — Implementation review, round 1: the readers moved to
  `programme/watch/host.rs` (the judgement stays pure in `watch.rs`);
  `judge` names every variant instead of `_`; `Argv::None` is
  `Argv::NoMatch`; the registry's fields are private; the sessions
  directory comes from `CLAUDE_CONFIG_DIR` itself, not from the projects
  directory's parent; `--end-dead` gives the shared release the hook's
  deadline and its re-read has a unit test (`skip_reason`); the
  integration tests fail on CI without `pgrep` instead of skipping. A
  killed registry entry for an id that is not a uuid is judged from the
  registry alone (`dead`), as Behaviour's "registry evidence only" says;
  State's "`pgrep` exit 1" applies to uuid ids. The fleet-pack refresh
  rides this branch by worktree-task's Start step.
- 2026-12-02 — t11 (#703) merged before this PR: rebased onto it, its
  `Store::ended_at` is the one used (this branch's identical copy fell
  away), and the CLI wiring sits beside its `launches` and `wait`.
- 2026-12-02 — Measured in the pilot: a `kill -9`ed session read `alive`
  for a moment because an orphaned child still had its uuid in argv, then
  `dead`. The safe direction; t22's 60 s cadence absorbs it.

## Verification

- Phase 1: a claim held by session S whose registry file names a pid that
  was spawned, killed and reaped (a zombie answers `kill(pid, 0)`), the
  claim refreshed 10 min ago → `watch --json`
  lists S `dead`; `--end-dead` deletes the claim and says `freed S: 1
  claims` → test `a_killed_pid_is_dead_and_end_dead_frees_its_claim` → passes
- Phase 1: a claim held by S whose registry pid is a live `sleep`, its
  transcript's mtime 31 min ago → S `silent`, `silent_min` 31; `--end-dead`
  frees nothing → test `a_transcript_older_than_30_min_is_silent` → passes
- Phase 1: a claim held by S with `claims/ended/S` and no process → S
  `ended`; `--end-dead` leaves the claim → test
  `a_clean_tombstone_is_ended_and_never_freed` → passes
- Phase 1: registry file gone, a live process with no uuid in argv,
  transcript 1 min old → `unknown`, `--end-dead` frees nothing → test
  `a_hung_up_session_with_a_fresh_transcript_is_not_freed` → passes;
  with the transcript removed the same session reads `dead` and is freed
- Phase 1: integration tests pass `CLAUDE_CONFIG_DIR` and
  `RELAIS_STATE_DIR` through `Command::env`, set mtimes with
  `File::set_modified`, and skip with a line when `pgrep` is absent →
  7 pass, none skipped, three parallel runs; first a shared session id
  made one test's `relais … --session` another's live process (each test
  now has its own id), and a per-test `pgrep` probe found a sibling's
- Phase 1: the judgement is a pure function over injected evidence
  (registry answer, `pgrep` answer, transcript mtime, claim times, now);
  unit tests of it: an unreadable registry is
  `unknown`; a claim refreshed 1 min ago with no process is `alive`; the role from `from`; the newest `from` only;
  a `*.key` file is never opened; a `peerProtocol` 2 file is no evidence;
  an empty registry makes a holder `unknown`; a non-uuid id builds no
  pattern; text output sanitised; `--json` order and `[]`; a `from`-only driver named nowhere is `ended`; a busy lock
  writes the tombstone and says so → 12 `programme::watch` unit tests and
  the CLI row test pass; the busy lock and a hung fake `pgrep` (cut at
  2 s, `unknown`, nothing freed) are integration tests; clippy clean
- Phase 1: piloted, `relais programme watch drive-only --json` on this
  real programme, read-only → exactly one `driver` row, `alive`, whose
  `tickets` equal the ids of the `work` claims in its claims directory,
  and the wall time → one row: `73cfad9a…`, `driver`, `alive`,
  `silent_min` 0, pid 97625, tickets t11, t12, t20 (the three files in
  its claims directory); 1.8 s wall at load 22
- Phase 1: piloted on a throwaway programme with a scratch
  `RELAIS_STATE_DIR`: claim a ticket under a real `claude -p
  --session-id <uuid>` (haiku), `kill -9` it → `watch` lists it `dead`,
  `--end-dead` frees its claim → `alive` before the kill (registry pid);
  right after it `alive` once (an orphaned child still had the uuid in
  argv), then `dead`; `--end-dead` printed `freed <uuid>: 1 claims`, the
  claim file went, and `watch` then printed `[]`

## Implementation review

- implementation-review (opus): round 1 approve-with-changes, 2 blocking fixed (exhaustive `judge`, `registry_file`), CI pgrep guard fixed; pack churn deliberate (Start step); Delta approve; 76k+41k tok, 90+50 s.
- backend (sonnet): round 1 approve-with-changes, bounded shared release and `skip_reason` test fixed; Delta approve; 59k+29k tok.
- lang:rust (sonnet): Delta approve-with-changes; deliberate: no `SessionUuid` newtype, `registry_dir` twins `claude_projects_dir` (follow-up with f65); 39k+32k tok.
- architect (sonnet): readers moved to `watch/host.rs`; Delta approve; deliberate: no `WatchRow` type, deadline constant stays in `hook::respond`; 46k+28k tok.
- unix (sonnet): round 1 approve; low on the per-session `pgrep` worst case documented. Deliberate low: one help line over width.
- After the rebase onto t11: implementation-review (opus) and all four profiles re-ran on tree ce0106e3ffa9: approve.

## Outcome

Shipped: `relais programme watch <slug> [--json] [--end-dead]`, judging each claim session and the driver that handed it from Claude Code's session registry, `pgrep` and transcript age, and freeing only `dead` rows after a second read. Not done here: the skill reading it (t21), the launchd job (t22), reading t11's launch records. Surprise: the interactive driver has no uuid in argv and nothing in relais recorded its pid, but Claude Code's own registry carries it; and in tests one session's `relais … --session <id>` is another's live process.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=cf9be0217e85 -->
