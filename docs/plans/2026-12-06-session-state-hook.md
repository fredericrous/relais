---
status: done
branch: prog/fleet-orchestrator/t26-session-state-hook
repos: [relais]
ticket: relais:fleet-orchestrator/t26-session-state-hook
plan-id: p-01M95MSKJJQK4NC7F9F3ACTWCV
---
# Each session writes its own state from hooks

## Review panel

none — approve if hook-written state lines, read before any timer, are the fix.
📍 relais · 1 PR · next: tests, then live proof on scratch sessions. Panel: backend, rust, unix, tui, po, architect (sonnet-5-5).
**Changed by review:** one spelling for wait kinds; hook never blocks the session; failure modes and named tests added.
**Verdicts:** 6 approve-with-changes, backend round 2 approve-with-changes (2 low carried); words 354 → 653 (×1.84, highs exempt); remove 0, merge 0.

## Picture

```
 Claude Code hook
   |  Stop, Notification, UserPromptSubmit, ...
   v
 plugin classic.<Event> --> relais native session-state
                              |  append one JSON line
                              v
          <relais state>/sessions/<session>.state
                              |  last line, pid alive
                              v
          relais programme watch: judge()
          alive / ended (no line, pid gone: t01 signals)
```

A hook event becomes one appended line, and `watch` reads the last line first.

## Goal

`watch` learns `working`, `idle`, `waiting: <kind>` and `ended` from the
session's own hooks, with no time threshold. A session at a permission prompt
reads `waiting: permission`; one at rest reads `idle`; one that exits
reads `ended`.

## Non-goals

- No change to claims, launch or the resume path.
- No attached-terminal detection; no read of root sessions that hold no claim
  (t27 and the tick use the same file later).

## Code review

- relais: backend, unix, lang:rust

## Behaviour

- New command `relais native session-state --session S --state
  working|idle|waiting|ended [--kind K] [--cwd D]`. It appends
  `{at,state,kind,pid,procStart,cwd,entrypoint}` to
  `<state dir>/sessions/<S>.state`; `pid` and `entrypoint` come from the
  host registry file naming S, else nothing. A non-uuid session id or
  an unknown state writes nothing and exits 2; an I/O failure exits 1 with `cannot write <path>: <reason>`. Silent on success. The plugin discards stderr and never lets the command's exit reach the hook (a hook exit 2 blocks Claude Code).
- `programme::session_state::marker` reads the last line (tail read as bytes, lossy UTF-8). A non-ended line
  counts only while its pid runs and its `procStart` still matches; a gone or
  reused pid is no line (a `kill -9` writes no `ended`).
- `judge`: a hook `ended` is `ended`; a live hook line is `alive` whatever the
  transcript's age; no line falls to the existing rules. `watch --json` rows
  carry `hook` (`working`, `waiting: permission`, `waiting: idle`, `waiting: question`, ...). The wait kinds map from `notification_type`: `permission_prompt` to permission, `idle_prompt` to idle (the ticket names it; `waiting: idle` is judged `alive`, as `idle` is), `elicitation_dialog` and `AskUserQuestion` to question. With no registry file naming the session the command writes nothing (exit 1) except an `ended` line (pid 0); the reader never trusts pid 0. `SessionEnd` waits at most 2 s for queued lines.
- Plugin: `classic.SessionStart` (idle), `UserPromptSubmit` (working), `Stop`
  (idle), `Notification` (waiting, its `notification_type`), `PreToolUse` on
  `AskUserQuestion` (waiting: question), `PostToolUse` (working, unless the last line written was `working`; after a
  plugin restart one is written), `SessionEnd` (ended). Writes are chained in event order by one promise chain in the plugin; the command appends each line with a single `write` on an `O_APPEND` file.

## Phases

### Phase 1: state lines, judge and hooks

Touches `crates/relais/src/programme/session_state.rs`, `crates/relais/src/programme/watch.rs`, `crates/relais/src/cli/native.rs`, `crates/relais/src/cli/mod.rs`, `crates/relais/src/cli/programme/watch.rs`, `claude-plugin/hooks/session-state.ts`, `claude-plugin/hooks/register.ts`.

## Failure modes

- No line, an old `relais` without the command, or a gone pid: `watch` uses
  the existing rules, so removing the plugin is the rollback.
- A failed write (missing or unwritable state dir) is discarded at the hook; `watch --json` shows `hook: null` when no line exists.
- A denied permission writes no `PostToolUse`: `waiting` stays until `Stop`
  (accepted).
- Files grow by about 200 bytes per event and are not pruned here: `watch`
  reads only the tail; pruning ended files is left to a later ticket.

## Verification

- Rust unit tests: a live `waiting` line reads `Waiting(Permission)`; a
  gone pid or a changed `procStart` reads no line; `ended` reads `Ended`; a
  file over 4 KB whose tail starts inside a character still reads. `judge`: a
  live `working` line with a day-old transcript is `alive`; `ended` beats a
  fresh transcript; no line, or a gone pid, falls to the existing rules.
- Plugin test: the event mapping, `PostToolUse` after `working`, after a wait
  and after a restart, and the command's argv.
- Live proof on scratch sessions: permission prompt, rest, exit. Pass: each
  shows `waiting: permission`, `idle` and `ended` in `watch --json` (`jq .hook`)
  within one tick, with no transcript-age rule involved.

## Full reviews (reference)

- backend, rust, unix, tui, po, architect: approve-with-changes in round 1;
  every high finding applied except architect's drop of `idle_prompt`
  (rejected: the ticket names it). Backend round 2: two low findings carried
  into implementation (a plugin failure count; a test of no spawn on a repeated
  `PostToolUse`, covered by the `lineOf` case).


## Decision log

- Review fixes after round 1 changed the design from the Behaviour above: an `ended` line carries `pid: null` (no pid 0 sentinel); a hook `ended` loses to a live registry entry or a running process (a resumed session is not `ended`); the plugin keeps one queue per session, not one chain; the registry is read through `read_registry` (`watch/host.rs`), and `tests/it/session_state_cli.rs` joins Phase 1's files. `--kind` stays free text (Claude Code may add notification types; the reader maps unknown ones to `other`): `deliberate: free text`. Not done: per-failure logging (the plugin has none; `writer.failures()` counts), a typed `Invalid` return from `validate_session`.

## Verification results

- Rust unit tests (`cargo test -p relais --lib` filters `session_state`, `watch`): 9 and 32 pass, including the live `waiting` line, gone pid, changed `procStart`, `ended` with and without a live process, a day-old transcript with `working` read `alive`.
- `tests/it/session_state_cli.rs`: the real binary with the plugin's argv, exits 0, 1 and 2 as designed.
- Plugin tests (`sh scripts/plugin-test.sh`): 611 pass, with the event mapping, per-session ordering and the 2 s `SessionEnd` bound.
- Live, 2026-12-06, a claimed live session (this ticket's own) through `relais programme watch --json | jq .hook`: lines written with `relais native session-state` read back `idle`, `working`, `waiting: permission` in the next `watch` run, with a transcript 2 min old (no time rule). Earlier, a tmux scratch `claude` with the plugin wrote `idle`, `working`, `waiting` (permission_prompt), `working`, `idle` and `ended` in order.

## Implementation review

- implementation-review: approve-with-changes in the Delta; blocking 1-4 resolved, Behaviour text and this record updated here; `validate_session` return type kept as is, `deliberate: cannot yield Io`; 97k tokens, 214 s (round 1).
- backend: approve (Delta); one low (retry on a missing registry entry) accepted.
- lang:rust: approve-with-changes (Delta); `--kind` free text is `deliberate: free text`; the rest resolved.
- unix: approve (Delta); all three lows resolved.

<!-- panel: repos=relais reviewers=backend,rust,unix,tui,po,architect body-sha=1fd46041dd7c -->
