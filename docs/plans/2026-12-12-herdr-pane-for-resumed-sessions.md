---
status: open
branch: prog/fleet-orchestrator/t40-herdr-pane-for-resumed-sessions
repos: [relais]
ticket: relais:fleet-orchestrator/t40-herdr-pane-for-resumed-sessions
---
# Sessions the watcher resumes get a herdr pane

## Non-goals

No pane for event model runs; no `claude --resume` opened on its own; no
change to how a resume is decided or stamped.

## Goal

A dead driver or root session the watcher resumes shows up in herdr's
`relais` workspace, tab `sessions`, as a pane named `<role> <first 8 of the
session id>`, reused by name when the same session is resumed again. herdr
stays off the critical path: any failure is one watch-log line and the resume
goes on.

## Phases

1. `relais programme follow <session> --exit-file <path> --label <name>`:
   a resumed session has no launch record, so the follower ends when the
   resume's `.exit` file (written by the detaching shell) exists, prints
   `ended (exit <n>)` and the `cd <dir> && claude --resume <id>` line, and
   renames its pane `<label> [ended]`. Without `--exit-file` the follower is
   unchanged.
2. In `cli/programme/` a shared `open_resume_viewer` (the t35 `open_viewer`
   machinery, tab `sessions`, bounded and logged the same way). Called after
   a successful `Resumer::resume` in `watch.rs` (driver) and
   `watch/roots.rs` (root), after the resume's stamp is written, so a pane
   failure cannot repeat or block a resume.
3. Tests: fake herdr records a pane named for the resumed session and
   runs the follower with the exit-file; a missing herdr leaves the resume
   `Resumed`.

## Verification

`cargo test -p relais herdr follow watch`; `cargo clippy`.

## Code review

backend, lang:rust, unix
