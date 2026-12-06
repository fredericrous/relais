+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = ["t01-root-session-states"]
+++
# What the orchestrator may do to a root session

## Question

For each root-session state t01 can read, what does the orchestrator do:
nothing, alert the person, submit a pending `next:` relay itself, resume the
session headless, or start a new session? A session with a terminal
attached may be one the person is typing in: may it ever be acted on? How
does this sit beside the clear-relay, so a relay is never submitted twice?

## Answer looks like

One action per state, with the condition that allows it and the guard that
stops a double action; recommendation first in each grilling round.

## Resolution

decided-by: person, 2026-12-06, in two grilling rounds (t01's states as input).

gist: an attached session is acted on only after 60 min idle with a pending `next:` line, through its own clear-relay; a stuck relay of a dead or detached session starts a fresh headless session; a dead root session is resumed headless; waits alert at 15 min headless, 30 min with a terminal.

- **Attached terminal, idle 60 min with a pending `next:` line:** the
  orchestrator asks the session's own clear-relay plugin to submit the line
  (nothing outside can type into a terminal session), and logs it to the
  digest. Otherwise an attached session is only alerted on. The person chose
  this over "never act" (recommended). How the plugin receives the request
  is [t20](t20-clear-relay-takes-an-outside-submit.md).
- **Stuck relay, source session dead or detached:** start a fresh headless
  `claude -p` on the `next:` prompt in the same cwd, at most once per line,
  and post it to the digest.
- **Dead root session, no handoff line:** resume it headless, as the watcher
  resumes a driver (once per 10 min, give up after 3 in 24 h). The person
  chose this over "alert, never resume" (recommended). The alert still goes
  out with its `claude --resume <id>`.
- **Waiting on the person:** an at-once alert after 15 min for a session with
  no terminal, after 30 min for one with a terminal.
- **No double action:** the clear-relay's own log (`arm`, `submit`,
  `disarm`) is read before any submit or fresh start; a line already
  submitted, or disarmed by a `turn-started`, is left alone.

Build: [t20](t20-clear-relay-takes-an-outside-submit.md),
[t21](t21-tick-watches-root-sessions.md).
