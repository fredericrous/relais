+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t01-root-session-states"]
repos = ["relais"]
+++
# Each session writes its own state from hooks

## Question

t01 read states from outside the process and fell back on time: silent
after 30 min, a permission prompt not separable from a long tool call.
Claude Code's hooks report the transitions themselves. In the relais
plugin, add hooks that append one line per change to
`<relais state>/sessions/<session>.state`: `working` (UserPromptSubmit),
`idle` (Stop), `waiting` with its kind (Notification: a permission prompt
or an idle prompt; PreToolUse on `AskUserQuestion`), `ended` (SessionEnd),
each with pid, `procStart`, cwd and entrypoint. `watch` reads the last line
first and falls back to t01's signals only when no line exists (a session
started before the hook, or killed with `kill -9`: pid gone).

## Look at

- t01's Resolution; the relais plugin's hooks (`crates/relais/src/hook/`,
  `claude-plugin/hooks`); Claude Code's hook reference for the exact
  Notification event kinds (not checked when this ticket was written).
- `crates/relais/src/programme/watch.rs` `judge()`.

## Answer looks like

A merged change and a live proof on scratch sessions: a session at a
permission prompt reads `waiting: permission`, one at rest reads `idle`,
one that exits reads `ended`, each within one tick and with no time
threshold involved.

## Resolution

gist: hooks append one state line per change to `<state>/sessions/<session>.state`; `watch` reads the last line first (alive or ended, no timer), and falls back to t01's signals when none holds.

Built by `relais native session-state` (the writer), `programme::session_state`
(the reader, `watch --json` rows carry `hook`) and the plugin's `classic.*`
handlers in `claude-plugin/hooks/session-state.ts`. Plan:
`docs/plans/2026-12-06-session-state-hook.md`.

Live proof, 2026-12-06, an interactive scratch `claude` in tmux with the
worktree's plugin and binary, state dir scratch: the session wrote `idle`
(start), `working` (prompt), `waiting` with `kind: permission_prompt` (at the
Bash prompt), `working` (after Yes), `idle` (Stop) and `ended` (`/exit`), each
with pid, procStart and cwd. No time threshold is involved. A headless
`claude -p` session writes `idle`, `working`, `idle`, `ended`.

Follow-ups left out: the human `watch` table does not show the hook text (the
JSON row does); `sessions/*.state` files are not pruned (about 200 bytes per
event); a denied permission leaves `waiting` until `Stop`; t27's tick reads the
same file.

