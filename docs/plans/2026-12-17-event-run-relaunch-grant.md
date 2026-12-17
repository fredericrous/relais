---
status: approved
branch: prog/follow-ups/f210-event-run-cannot-relaunch
repos: [relais]
ticket: relais:follow-ups/f210-event-run-cannot-relaunch
plan-id: p-01MA22B9ZCP8PW9FR1JE9PA7HB
---
# An event run relaunches its own ticket

## Review panel

pending

## Goal

The `ended` / parked / held event brief tells the model run to `relais
programme relaunch {slug} {id}`. On a `standing` or `approved` map `claim`
and `launch` refuse it with exit 8 "is driven by the tick": they pass only
inside a pass (`RELAIS_DRIVE_PASS=1`), and `strip_inherited` removes that
variable from every session the launcher starts, the event run included. The
prescribed path cannot succeed.

Fix: a run-scoped grant. The launcher sets `RELAIS_DRIVE_GRANT=<slug>/<id>`
on an event run whose event names a ticket, and nowhere else. `claim` and
`launch` accept the tick-driven check when the grant equals the ticket they
are asked for. A ticket session never carries a grant (stripped, then set
only for event runs), so it still cannot claim another ticket. The pause,
kill-switch and live-claim refusals are untouched.

## Steps

1. `greenlift-programme` `drive.rs`: `GRANT_ENV = "RELAIS_DRIVE_GRANT"` and
   `granted(slug, id) -> bool`.
2. `Launch` gains `grant: Option<String>`. `ClaudeCode::with_environment` sets
   `GRANT_ENV` from it; `strip_inherited` removes it first, so a session never
   inherits the caller's grant. Callers: ticket `launch` and the watch roots
   pass `None`; the drive's event run passes `<slug>/<id>` when the event has
   a ticket.
3. `claim` (`cli/programme.rs`) and `launch` (`cli/programme/launch.rs`): the
   tick-driven refusal also yields to `granted(slug, id)`.
4. Tests: an event run's environment carries the grant for its ticket only,
   and a ticket session's carries none (unit, `claude_code.rs`); a parked
   ticket on a `standing` map, relaunched by a process holding the grant,
   starts the ticket session, and the same command with another ticket's
   grant, or none, exits 8 (`programme_relaunch.rs`).
5. CHANGELOG line.

## Verification

`cargo test -p relais --test programme_relaunch`, `cargo test -p
greenlift-programme`, then the repository's checks.

## Code review

backend, lang:rust

<!-- panel: repos=relais -->
