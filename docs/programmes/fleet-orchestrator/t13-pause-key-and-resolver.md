+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t03-pause-is-machine-readable"]
repos = ["relais"]
+++
# A map's pause key is parsed, resolved and honoured by every reader

## Question

Add t03's `pause = { reason, until }` key: `parse.rs` accepts and validates
it (`relais programme check` reports a malformed one), `model.rs` carries
it, and a new `programme/pause.rs` resolves it once per invocation to held
or lifted (a date, or a `<repo>:<slug>/<id>` ticket read on its origin; an
unreadable repository holds). Then every reader t03 lists honours it:
`frontier` and the session-start hint skip a paused map; `list` shows the
reason and `until`; `next` parks with `parked: paused`; `claim` refuses a
new claim with exit 8; `watch --resume` skips the driver or ticket sessions
of a paused programme with `skipped <session>: paused`; the programme
skill learns the parked line.

## Look at

- t03's Resolution; `crates/relais/src/programme/parse.rs`, `model.rs`,
  `frontier.rs`, `hook/resume.rs`, `cli/programme.rs`,
  `cli/programme/watch.rs` `resume_driver`, `install/mod.rs`.
- The plan `ticket:` reference parser, to reuse its grammar.

## Answer looks like

A merged change with tests for each `until` form, a malformed key and an
unreadable repository, and a scratch map with a held pause that no reader
lists as ready and the watcher does not resume, until its `until` passes.

## Resolution

gist: a map's `pause = { reason, until }` key is parsed and checked, resolved once per call by `programme/pause.rs` (a day, or a ticket read closed on its origin ref; unreadable holds), and honoured by frontier, the session-start hint, list, next, claim (exit 8) and `watch --resume`.

- Plan: `docs/plans/2026-12-06-programme-pause-key.md`. Tests cover each `until` form, nine malformed keys, an unreadable repository, and a scratch map whose held pause no reader lists and the watcher does not resume, until its `until` passes.
- `watch --resume` finds a programme's checkout from the repo path its claims record; a programme whose claims record none is not seen as paused there (resume goes on as before).
- Follow-up for t16: move the follow-ups prose pauses into the key once this release is pinned.
