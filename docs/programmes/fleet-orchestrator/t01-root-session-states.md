+++
type = "research"
mode = "afk"
status = "open"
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
