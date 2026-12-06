+++
type = "research"
mode = "afk"
status = "open"
blocked_by = ["t02-what-it-may-do-to-a-root-session"]
repos = ["greenbelay", "relais"]
+++
# A session's clear-relay submits a pending line on an outside request

## Question

t02: after 60 min idle with a pending `next:` line, the orchestrator asks a
terminal session's own clear-relay plugin to submit it. Can the plugin
watch for an outside request (a file under its state directory, a signal)
while the session sits idle at the prompt, and submit as it does after its
countdown? What stops it from submitting into a session the person has
started typing in?

## Look at

- greenbelay's clear-relay plugin (its arm, countdown, submit and disarm
  path) and its log `~/.local/state/greenbelay/clear-relay/<sid>.jsonl`.
- t01's Resolution for how idle is read.

## Answer looks like

The request channel, the guard against a half-typed prompt, measured on a
scratch session, and a task ticket for the change.
