+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais", "greenbelay"]
+++
# What a root session's state can be read from outside it

## Question

A root session is one the person started and types in; it holds no
programme claim, so `relais programme watch` never lists it. From outside the
Claude process, which of these states can be told apart, and from what
signal: working, waiting on the person (an AskUserQuestion, a permission
prompt, a plain answer), idle and done, a `safe to /clear; next:` line whose
relay never fired, silent (alive, transcript stale), dead (process gone, no
SessionEnd)? And is a terminal still attached to it?

## Look at

- `~/.claude/sessions/` (Claude Code's session registry) and the transcripts
  under `~/.claude/projects/*/<session>.jsonl`: the last few events of a
  session in each state.
- `crates/relais/src/programme/watch*`: how the watcher reads liveness and
  transcript age today.
- The clear-relay log, `~/.local/state/greenbelay/clear-relay/*.jsonl`, for a
  relay that armed and never submitted.
- The `ListAgents` tool's view of other local sessions, if it reads a
  different source.

## Answer looks like

A table: state, signal, how it is read, false-positive risk (a long tool
call read as silent, a person reading read as waiting). One line on whether
an attached terminal can be detected. Each state the signals cannot tell
apart is named.

## Resolution

Relais inspect run `run-661f0c94f0ce5-1601a`, 2026-12-06: read 9 session
registry files, the transcript tails and the clear-relay logs; no session was
started. Items marked inferred had no live sample.

gist: registry + transcript tail + clear-relay log tell apart working, idle, silent, dead-by-pid and a stuck relay; a pending question shows in the transcript, a permission prompt does not; tty is readable.

| State | Signal | False-positive risk |
|---|---|---|
| working | registry `status=busy`, pid alive, transcript < 30 min; last event `tool_use` with no result | a long tool call reads silent; `busy` can outlive the work |
| waiting: question | last `tool_use` is `AskUserQuestion` with no `tool_result` | an interrupted question may never get a result (inferred) |
| waiting: permission prompt | none: looks like a running tool call | not separable (inferred, no sample) |
| idle / waiting on a plain answer | last assistant `end_turn`, registry `status=idle` | `status` is last-written, not live |
| parked / done | last assistant text holds `safe to /clear; parked:` | text, not a flag |
| relay never fired | clear-relay `<sid>.jsonl`: `arm` then `failure` (e.g. `clear-refused`), no `submit` | an `arm` then `disarm` with `cause: turn-started` is the person typing, not stuck |
| silent | pid alive, transcript mtime > 1800 s (`watch.rs` `SILENT_AFTER_SECS`) | an idle person is silent too; only registry `idle` separates them |
| dead | registry file present, pid gone (`kill -9` leaves the file) | pid reuse; the registry's `procStart` is the stronger identity, unread today |

- **Attached terminal:** yes, `ps -o tty= -p <pid>` gives `ttysNNN` for an
  interactive CLI and `??` for an `sdk-cli` one; the registry's `entrypoint`
  (`cli` / `sdk-cli`) says the same. The watcher reads neither.
- **Today's watcher** (`watch.rs` `judge()`, `watch/host.rs` `parse_entry`)
  judges only claim holders and reads `peerProtocol`, `sessionId`, `pid`,
  `cwd`, never `status`, `kind`, `entrypoint`, `procStart` or tty.
- Not separable from outside: a permission prompt from a long tool call;
  a person who left from one still reading. No host-side end record exists
  for a root session, so an ended one looks dead (inferred).
- Not read: greenbelay's own registry reader
  (`greenbelay-guard/src/host_session.rs`); t02 should read it before
  choosing a second reader.

Revised 2026-12-06 (re-chart): this read only signals from outside the
process and missed Claude Code's own hooks. A Stop, Notification,
UserPromptSubmit and SessionEnd hook can write each state as it happens,
which also separates a permission prompt from a long tool call. Build:
[t26](t26-session-state-hook.md).
