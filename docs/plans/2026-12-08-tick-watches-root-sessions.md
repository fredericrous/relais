---
status: done
branch: prog/fleet-orchestrator/t21-tick-watches-root-sessions
repos: [relais]
adrs: [ADR-0092, ADR-0097]
ticket: relais:fleet-orchestrator/t21-tick-watches-root-sessions
plan-id: p-01M9BAFWPCGH1WYG0ECATVVBZ5
---
# The tick watches root sessions

## Review panel

👉 **Decide:** none — approve if one tick pass can judge root sessions from hook lines and act only on detached ones.
📍 relais · 2 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** caps and pending keys for relay starts; give-up said once with a `cd` resume line; stop prints `would` lines only.
**Verdicts:** round 2: 1 approve, 3 approve-with-changes; 6 carried into implementation; words 1336 → 1699 (×1.27, high findings); remove 0, merge 1.
📄 Full reviews: [2026-12-08-tick-watches-root-sessions.reviews.md](2026-12-08-tick-watches-root-sessions.reviews.md)

## Picture

```
sessions/*.state (24 h), less claims, launches, model runs
  last line + pid/procStart + registry + pgrep
  -> ended | alive | dead;  attached = entrypoint cli
attached ................. roots.json only
dead, detached, working .. resume: now, +1, +5 min, give up
alive, detached, waiting . one model run per wait line
clear-relay log, last cycle failed, source dead/detached:
  drive line ............. skipped (drive --all has it)
  other next: line ....... one fresh claude -p per line
```

The tick sorts each root session by its hook line and acts only on
detached ones; the person's attached sessions are only listed.

## Goal

`relais programme tick` (through `watch --all --resume`) judges the root
sessions too, not only claim holders, and acts on them by the revised t02:
a dead detached session is resumed headless, a stuck relay of a dead or
detached session gets one fresh headless session, a headless session found
waiting is handed to a model run, and an attached session is left alone and
listed for the digest (t19).

## Non-goals

- No digest and no paging: t19 builds them from `actions.log`,
  `events.jsonl` and the `roots.json` snapshot this writes.
- No action on an attached session, alive or dead, and no outside submit
  (t20 dropped).
- No change to the claim holders' judgement, the driver resume ladder
  (10 min, 3 in 24 h) or `watch`'s stdout rows: the root sessions are not
  printed as rows (the drive skill and the tests parse those).
- No pruning of `sessions/*.state` (t26's follow-up).
- A dead root session whose last line is `idle` or `waiting` finished its
  turn: it is not resumed (nothing was cut short), only listed.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

Root sessions are read only by an acting `watch --all` with `--resume` (the
tick). The root set: every `<state>/sessions/<uuid>.state` whose file was
written in the last 24 h (`ROOT_WINDOW_SECS`), minus the sessions that hold
or handed a work claim in any programme (the claim listing), that have a
launch record (`launches/<session>.launch.json`, ticket sessions), that
are a tick model run (any `drive/*/events.json` entry, `run_sessions_since`,
which includes the root store's relay and wait runs). A resumed root keeps
its id (`--resume` without `--fork-session`); Phase 2 checks that live.
The 24 h bound keeps old state files (one on this host, from 2026-12-06)
from being resumed when the tick first runs.

Each root session is judged from its last line, read raw (a new
`session_state::last_record`; `marker()` drops a dead pid):

- `ended`: ended, nothing done;
- the pid runs and its start time equals `procStart`: alive, with the
  line's state;
- otherwise, when the registry names no live pid for it and `pgrep -f` finds
  no process with its id (a `claude --resume <id>` elsewhere): dead; any
  probe that does not answer (pgrep exit 2 or more, a spawn error, its 2 s
  budget, as `probe_argv` reads it today): unknown, nothing done. The
  judgement is pure over the probe answers, so unknown is unit-tested; the
  pid check is `greenlift_core::procs::same_process`.

Attached: the line's `entrypoint` is `cli`; `sdk-cli` or any other value is
detached; with no entrypoint, a live pid whose `ps -o tty=` names a tty is
attached, and a dead one with no entrypoint is attached (left alone).

Actions, each under the kill switch (`orchestrator stop` acts on none:
one `would <action> <id>` stderr line each, never in `actions.log`):

- **Dead, detached, last line `working`:** resumed with `claude --resume
  <id> -p <prompt> --permission-mode bypassPermissions` in its line's cwd
  (else the registry's or the transcript's), as the driver resume spawns it.
  Ladder `ROOT_LADDER = [0, 60, 300]` s, each delay from the previous
  resume: the first at once, the second 1 min after, the third 5 min after
  the second, then give up (boundary tests at 59 and 60 s): one `gave up root` line and one
  `{"at":"<rfc3339>","kind":"session_given_up","source":"root","session":"<uuid>","reason":"resumed 3 times"}`
  line appended to `orchestrator/events.jsonl` with `O_APPEND` in one write
  of the line and its newline (the shape t19's pager reads, agreed with t19's
  session on 2026-12-08). The stamp's `gave_up_at` is written first and
  checked on every later tick, so the give-up is said and appended once.
  `append_event` moves from `cli/programme/drive.rs` to the lib beside
  `orchestrator::events_path`, and both callers use it. The stamp
  `watch/roots/resumed/<id>` (the driver `Stamp` format, its 24 h window)
  and its lock bound it. `decide(stamp, now, ladder)` resumes with no stamp,
  then when `now - last_at >= ladder[count]`, and gives up at
  `count >= ladder.len()`; the driver passes `[0, 600, 600]`, so its rule is
  unchanged (its existing test pins it).
- **Stuck relay:** the clear-relay log is
  `$XDG_STATE_HOME/greenbelay/clear-relay/<id>.jsonl`, else
  `$CLAUDE_CONFIG_DIR/state/greenbelay/clear-relay`, else
  `~/.local/state/greenbelay/clear-relay` (greenbelay's own rule; an empty or relative variable counts as unset). A log is
  stuck when its last `arm` is followed by a `failure` carrying a `prompt`
  and nothing after it, the failure under 1 h old (an older one was likely run by hand). Its session must be dead,
  ended or detached by the rules above (a live attached session is the
  person's). A prompt `resume <repo> <slug> drive: …` is skipped and said
  once (`skipped relay <id>: a drive line, the tick drives it`): t27's
  `drive --all` drives every approved programme, so a second driver would
  duplicate it. A marker named for `relay:<id>:<failure time>` under
  `watch/roots/skipped/` marks the skip said, outside the root store. Any other prompt starts one fresh `claude -p <prompt>` in the
  failure's cwd, with bypass permissions, detached, keyed
  `relay:<id>:<failure time>` in the root store, so once per line.
- **Alive, detached, `waiting`:** one model run (the large model, as for a
  t27 `held`) keyed `wait:<id>:<line at>`, so once per wait. Its brief
  names the session, its cwd, pid, wait kind and transcript, says it cannot
  type into the session, and gives two ways out: answer it (stop the pid
  after checking its start time, then `claude --resume <id> -p '<answer>'
  --permission-mode bypassPermissions` in its cwd, detached) or hold it
  (change nothing, end `HELD <reason>`). A session the run stopped has `waiting`
  as its last line, so the ladder never resumes it.
- **Caps and order, for relay starts and wait runs alike:** t27's caps, 3 a
  pass and 20 a rolling day, counted over the root store alone (the drive
  stores keep their own). Each key is written `pending` under the root
  store's lock before the spawn, as t27 does; a failed spawn counts one
  attempt, and a key is given up after t27's 3 attempts. Every spawn goes
  through the existing `ClaudeCode` launcher and resumer: stdin `/dev/null`,
  output to files under the state dir, its own session, so a signal to the
  tick does not reach it.
- **Attached:** nothing done. Every root session judged this tick is written
  to `watch/roots.json` (session, state, hook, attached, cwd, at; `unknown`
  included), replaced each tick by a write to a temporary file in the same
  directory and a rename, for t19's digest.

The root store is `<state>/drive/_roots/events.json` in t27's `Store`
format, so `run_sessions_since` counts the relay sessions and the wait runs
toward the spend ceiling with no change to it. A resumed root session's own
transcript is not counted, as a resumed driver's is not today.

Every action is one stderr line and one `actions.log` line, with `-` for the
slug and `tickets=-`:
`resumed root <id>: pid <p> in <cwd>`,
`gave up root <id>: resumed 3 times; resume it with: cd <cwd> && claude --resume <id>` (cwd shell-quoted),
`relayed <id>: fresh session <run> in <cwd>`,
`skipped relay <id>: a drive line, the tick drives it`,
`handed <id>: waiting (<kind>), model run <run>`, and `failed <id>: …` as
today. A root ladder step that waits prints nothing (one line a minute
would fill `launchd.err`); `busy` is stderr only. `log_line` already escapes
CR and LF; golden tests cover the new kinds, and none starts with `freed`, the
verb f66 counts. A per-session failure is a `failed` line and makes the
command exit 1, as a driver's does today.

## Phases

- [x] Phase 1 — rules, readers and acting, one commit series: `crates/relais/src/programme/watch/roots.rs` (root judgement over probe answers, attached, relay cycle parse, drive-line test, root brief and prompt), `crates/relais/src/programme/watch/resume.rs` (ladder parameter, root actions and lines), `crates/relais/src/programme/session_state.rs` (`last_record`), `crates/relais/src/programme/watch.rs` (module), `crates/relais/src/programme/drive.rs` (root store path), `crates/relais/src/programme/orchestrator.rs` (`append_event`), `crates/relais/src/cli/programme/watch.rs` (gather, exclude, act, snapshot), `crates/relais/src/cli/programme/drive.rs` (uses the moved `append_event`); unit tests in those files and integration tests in `crates/relais/tests/programme_watch.rs` with the fake `claude`.
- [x] Phase 2 — live proof on scratch sessions (scratch `RELAIS_STATE_DIR` and `XDG_STATE_HOME`, the worktree's binary and plugin); docs: `claude-plugin/skills/programme/SKILL.md` if it names what the tick watches, the ticket's Resolution `docs/programmes/fleet-orchestrator/t21-tick-watches-root-sessions.md`, a release fragment under `changes/`.

## Verification

- Unit: the judgement table (ended, alive, pid reused, dead, unknown),
  attached by entrypoint and tty, the ladder (0, +1, +5, give up; driver
  ladder unchanged), the relay cycle (failure last; failure then arm; arm,
  clear, submit; disarm), the drive-line test.
- Integration (`programme_watch.rs`, fake `claude`): a killed detached root
  session with last line `working` is resumed on the next `watch --all
  --end-dead --resume`, not again within 1 min; an attached one is untouched
  and listed in `roots.json`; a stuck relay starts one fresh session, and a
  second tick starts none; a drive line starts none; each action is one
  `actions.log` line; under `orchestrator stop` nothing starts.
- Live proof (ticket's answer): scratch state and clear-relay dirs; a
  killed headless `claude -p` root session is resumed on the next tick; a
  synthetic stuck relay starts a fresh session once; a tmux attached
  `claude` is untouched; each action is one `actions.log` line.

## Decision log

- 2026-12-08 — Only a dead session whose last line is `working` is resumed:
  an `idle` or `waiting` one ended its turn, and a resume would only start a
  turn with nothing to do.
- 2026-12-08 — Drive lines from a stuck relay are skipped, because t27's
  tick drives every approved programme each minute.
- 2026-12-08 — `pgrep -f <id>` also matches a tick run whose brief names
  the id (a wait run): the session reads alive while it runs, which is safe.
- 2026-12-08 — A live process with a tty is attached whatever its
  entrypoint: measured, a terminal `claude` started from a shell that
  inherited `CLAUDE_CODE_ENTRYPOINT=sdk-cli` registers as `sdk-cli`.
- 2026-12-08 — The CLI side lives in a new `cli/programme/watch/roots.rs`
  beside `watch.rs`, which was already 875 lines; the skill needs no
  change (it names no watcher scope).
- 2026-12-08 — Root rows go to `watch/roots.json`, not `watch`'s stdout,
  so the drive skill's and the tests' row parsing is unchanged.
- 2026-12-08 — A skipped drive line is a marker file under
  `watch/roots/skipped/`, outside the root store, so a skip counts toward
  no run cap and no spend.
- 2026-12-08 — The wait runs' model is resolved once per pass: a bad
  setting fails once and holds back only the wait runs.
- 2026-12-08 — Rebased on t28's budget brownout: past `DownshiftAll` a
  root resume, relay and wait run move to the cheaper model, as the
  driver's do (no map, so no override holds them back); root launches
  carry no relais tier cap, as t27's event runs.

## Record

- Unit: `programme::watch::roots` (judgement table, attached, plan, relay
  cycle, drive line, relay dir, quoting), `resume.rs` (root ladder 59/60 s
  and 299/300 s, driver ladder unchanged, golden root lines) → pass.
- Integration `tests/programme_watch.rs`: dead detached root resumed once
  then silent in its first minute; attached untouched and listed; stuck
  relay one fresh session, drive line skipped once; stop prints `would`
  once and starts nothing; give-up said and appended once; a waiting
  headless session handed to one `opus` run; a failing spawn retried 3
  times then said once; past `DownshiftAll` the wait and relay runs on
  `sonnet` → pass.
- Live (scratch state, real `claude`): killed headless session resumed on
  the next tick, id kept, second step after 1 min; stuck relay one fresh
  session; attached tmux session untouched alive and dead; one
  `actions.log` line each → as expected. Details in the ticket Resolution.

## Implementation review

- implementation-review (opus) + backend, lang:rust, unix, tui (sonnet), 5 rounds (2 after the rebase on t28); final: 4 approve, backend approve-with-changes (low only).
- Fixed: root resumes, relays and wait runs follow t28's budget step; attached-unknown left alone, `Attachment` enum, exhaustive matches, failures said once, give-up page retried, unrecorded run counted, wait and spawn-retry tests.
- Carried (low): `start_one` returns `(Action, bool)` not an enum; the spent-attempts `next` is a resume hint even for a relay or wait run; a disk-full store write after a spawn may still start a second run (the line says so).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=48566089cf00 -->
