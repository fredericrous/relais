+++
type = "research"
mode = "afk"
status = "closed"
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

## Resolution

Relais inspect run `run-661f0ccb9c8c2-1020d`, 2026-12-06: read the parser,
the readers and both pause paragraphs; nothing was run.

gist: a one-line `pause = { reason, until }` key in the map's front matter, beside `status`; `until` is a date or `<repo>:<slug>/<id>`, lifted when that ticket reads closed on its origin; no fleet-wide pause yet.

```toml
+++
status = "standing"
pause = { reason = "laptop saturated; follow-ups wait for the cluster", until = "homelab:agents-many-nodes/an-t05" }
+++
```

- **Not a status:** a `paused` status would drop `approved` and its date.
  **Not a state-dir file:** a pod orchestrator would never see it.
- **Lifting:** one resolver (a new `programme/pause.rs`), run once per
  invocation with today's date. A ticket `until` lifts when that ticket reads
  `status = "closed"` on its repository's origin; a repository it cannot read
  keeps the pause, saying so (fails closed). Reuse the plan `ticket:` grammar.
- **Readers** (verified by LSP): `parse.rs` `parse_map_front_matter` (rejects
  unknown keys today), `model.rs`, `frontier.rs` `ready()` and the
  session-start hint through `hook/resume.rs`, `cli/programme.rs`
  `frontier_command`, `list_command`, `next_command`/`skipped`/`parked_output`
  (new `parked: paused`, which wins over `next due`), `claim_command` (exit 8
  on a new claim), `cli/programme/watch.rs` `resume_driver` (skip a paused
  driver; how a claim key maps to a checkout is unverified),
  `install/mod.rs` (the skill's known parked lines).
- **Fleet-wide pause:** not needed now: the two real pauses are per
  programme, and host saturation is a capacity figure `greengate slots`
  already holds. A stop for every programme stays fog (the kill switch).
- **Order:** ship the parser and readers, pin the release in relais and
  decisions, then move the two prose pauses into the key. An older binary
  reads the key as invalid, which holds the drive.

Tickets: [t13](t13-pause-key-and-resolver.md),
[t14](t14-readers-honour-a-pause.md),
[t15](t15-watcher-holds-a-paused-driver.md),
[t16](t16-move-the-follow-ups-pauses.md).
