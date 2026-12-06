+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t03-pause-is-machine-readable"]
repos = ["relais"]
+++
# The map's pause key parses and resolves to held or lifted

## Question

Add t03's `pause = { reason, until }` key: `parse.rs` accepts and validates
it (`relais programme check` reports a malformed one), `model.rs` carries it,
and a new `programme/pause.rs` resolves it once per invocation to held or
lifted (a date, or a `<repo>:<slug>/<id>` ticket read on its origin; an
unreadable repository holds).

## Look at

- t03's Resolution; `crates/relais/src/programme/parse.rs`
  `parse_map_front_matter`, `model.rs` `MapMetadata`.
- The plan `ticket:` reference parser, to reuse its grammar.

## Answer looks like

A merged change with tests for each `until` form, a malformed key, and an
unreadable repository.
