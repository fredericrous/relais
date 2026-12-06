+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "decisions"]
+++
# A programme's pause is something tools read

## Question

The person pauses a programme by writing a paragraph at the top of its
map's `## Handoff` (relais and decisions follow-ups, 2026-12-05). Nothing
reads it: the session-start hint still lists the paused drive as ready, and
an orchestrator would start it. Where should a pause live so `frontier`,
`next`, the session-start hint, the watcher's `--resume` and the
orchestrator all honour it: a map front-matter key (`paused`, with a reason
and an `until` that is a date or a ticket), a status, or a file in the
state directory? Is a pause on one programme enough, or is a fleet-wide
pause needed too?

## Look at

- The pause paragraphs in `docs/programmes/follow-ups/map.md` here and in
  `decisions/docs/programmes/follow-ups/map.md`.
- The map front matter parser and `relais programme check`
  (`crates/relais/src/programme/parse.rs`, `model.rs`).
- Who prints ready drives: `relais programme list`, `next`, and the
  session-start hook.

## Answer looks like

The chosen form with an example, each reader that must honour it, how an
`until = "<repo>:<slug>/<ticket>"` lifts itself when that ticket closes, and
one task ticket per reader to change.
