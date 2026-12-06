+++
type = "task"
mode = "afk"
status = "open"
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
