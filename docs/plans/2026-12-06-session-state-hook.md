---
status: active
branch: prog/fleet-orchestrator/t26-session-state-hook
repos: [relais]
ticket: relais:fleet-orchestrator/t26-session-state-hook
---
# Each session writes its own state from hooks

## Picture

```
 Claude Code hook ──> plugin classic.<Event> ──> relais native session-state
 (Stop, Notification,                                  │ append one JSON line
  UserPromptSubmit, ...)                               ▼
                         <relais state>/sessions/<session>.state
                                                       │ last line, pid alive
                                                       ▼
                     relais programme watch: judge() ─> alive / ended
                     (no line, or pid gone: t01's signals, as today)
```

## Goal

`watch` learns `working`, `idle`, `waiting: <kind>` and `ended` from the
session's own hooks, with no time threshold. A session at a permission prompt
reads `waiting: permission_prompt`; one at rest reads `idle`; one that exits
reads `ended`.

## Non-goals

- No change to claims, launch or the resume path.
- No attached-terminal detection; no read of root sessions that hold no claim
  (t27 and the tick use the same file later).

## Code review

- relais: unix (a file appended from many short processes, pid reuse),
  lang:rust.

## Behaviour

- New command `relais native session-state --session S --state
  working|idle|waiting|ended [--kind K] [--cwd D]`. It appends
  `{at,state,kind,pid,procStart,cwd,entrypoint}` to
  `<state dir>/sessions/<S>.state`; `pid` and `entrypoint` come from the
  host registry file naming S, else the parent pid. A non-uuid session id or
  an unknown state writes nothing and exits 2. Silent on success.
- `programme::session_state::marker` reads the last line. A non-ended line
  counts only while its pid runs and its `procStart` still matches; a gone or
  reused pid is no line (a `kill -9` writes no `ended`).
- `judge`: a hook `ended` is `ended`; a live hook line is `alive` whatever the
  transcript's age; no line falls to the existing rules. `watch --json` rows
  carry `hook` (`working`, `waiting: permission`, ...).
- Plugin: `classic.SessionStart` (idle), `UserPromptSubmit` (working), `Stop`
  (idle), `Notification` (waiting, its `notification_type`), `PreToolUse` on
  `AskUserQuestion` (waiting: question), `PostToolUse` (working, only after a
  wait), `SessionEnd` (ended). Writes are chained in event order.

## Verification

- Rust unit tests for the line, the marker's pid rules and `judge`; a plugin
  test for the event mapping and the command line.
- Live proof on scratch sessions: permission prompt, rest, exit.
