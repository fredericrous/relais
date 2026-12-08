+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t02-what-it-may-do-to-a-root-session", "t26-session-state-hook", "t27-tick-drives-programmes"]
repos = ["relais"]
+++
# The tick watches root sessions and acts by the revised t02

## Question

`relais programme watch --all` judges only claim holders. Add root sessions
from t26's state lines, with `procStart` as identity and `entrypoint` or tty
to tell an attached session, and act by the revised t02: resume a dead
detached one headless (at once, after 1 min, after 5 min, then give up and
log an at-once event, which t19 pages once it lands); start one fresh headless session on a stuck relay of a dead or
detached one; hand a headless session found waiting to a model run (t27's
event call); leave an attached session alone and list it in the digest.

## Look at

- t01, the revised t02, t26; `crates/relais/src/programme/watch.rs`,
  `watch/host.rs`, `cli/programme/watch.rs` (`act`, `resume_driver`).

## Answer looks like

A merged change and a live proof on scratch sessions: a killed detached
root session is resumed on the next tick, a stuck relay starts a fresh
session once, an attached session is untouched, and each action is one
action-log line.

## Resolution

gist: `watch --all --resume` (the tick) judges root sessions from their t26 hook lines and acts only on detached ones: resume a dead one mid-turn (now, +1, +5 min, give up), one fresh session per stuck relay line, one model run per wait; attached ones are listed in `watch/roots.json`.

Plan: `docs/plans/2026-12-08-tick-watches-root-sessions.md`. Built in
`programme::watch::roots` (the rules) and `cli/programme/watch/roots.rs`
(evidence and spawns).

- Root set: `<state>/sessions/*.state` written in the last 24 h, less claim
  holders, launch-record sessions and the tick's own model runs. Identity is
  the line's pid and `procStart`; a session another process runs (a
  `claude --resume` elsewhere) is alive.
- Attached: entrypoint `cli`, or a live process with a tty. Measured: a
  terminal `claude` started from a shell that inherited
  `CLAUDE_CODE_ENTRYPOINT=sdk-cli` registers as `sdk-cli`, so the tty
  check is what catches it while it lives; a dead one is judged by its
  entrypoint alone.
- Dead detached, last line `working`: resumed on the ladder 0, 60, 300 s;
  the fourth time it is given up with one `session_given_up` line
  (`source: root`) in `orchestrator/events.jsonl`, the shape t19 pages.
  An `idle` or `waiting` dead session ended its turn and is not resumed.
- Stuck relay: greenbelay's clear-relay log whose last event is a `failure`
  with a prompt, under 1 h old, of a session that is not live and attached.
  A `resume <repo> <slug> drive:` line is skipped (said once): t27's tick
  drives it. Any other line gets one fresh `claude -p`, keyed
  `relay:<id>:<time>` in `drive/_roots/events.json`, so the spend ceiling
  counts it.
- Waiting headless session: one model run (the large model) per wait line,
  briefed to answer it by resuming it with the answer, or hold it.
- Caps 3 a pass and 20 a day over the root store; the kill switch starts
  nothing and prints `would …` lines once per stop.

Live proof, 2026-12-08, scratch `RELAIS_STATE_DIR` and `XDG_STATE_HOME`,
real `claude` and the worktree binary (the installed plugin writes no state
lines yet, so the `working` lines were written with the worktree's
`relais native session-state`, the command t26's hook calls):

- a headless `claude -p` session killed with `kill -9` was resumed on the
  next tick (`resumed root 8ec968b0…: pid 71973`); the resumed process kept
  the session id (its registry file names it); a tick 20 s later did
  nothing; once that process was stopped, the tick a minute after the
  first resume resumed it again (the ladder's second step);
- a synthetic stuck relay started one fresh session (`relayed 57f180e1…:
  fresh session 15728215…`), which answered `relayed`; the next tick
  started none;
- an interactive `claude` in tmux (`entrypoint: cli`) was left alone alive
  and after `kill -9`, and is listed `attached: true` in `roots.json`;
- each action was one `actions.log` line.

Follow-ups: the hook line could record the tty, so a dead terminal
session with an inherited `sdk-cli` entrypoint is not read as detached; a
wait run's `HELD` is in its result file only and is not paged; a resumed
root session's own spend is not counted (as a resumed driver's is not).

