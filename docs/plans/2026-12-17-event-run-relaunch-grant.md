---
status: approved
branch: prog/follow-ups/f210-event-run-cannot-relaunch
repos: [relais]
ticket: relais:follow-ups/f210-event-run-cannot-relaunch
plan-id: p-01MA22B9ZCP8PW9FR1JE9PA7HB
---
# An event run relaunches its own ticket

## Review panel

Backend and rust seats ran (small env-var change; other seats skipped): both approve-with-changes, accepted: observable checks, help text, shared helper, extra negative tests.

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
kill-switch and live-claim refusals are untouched. Like `RELAIS_DRIVE_PASS`, the grant guards against accidents, not a hostile shell. A slug is a directory name and an id a file stem, so `<slug>/<id>` is unambiguous.

## Steps

1. `greenlift-programme` `drive.rs`: `GRANT_ENV = "RELAIS_DRIVE_GRANT"` and
   `granted(slug, id) -> bool`.
2. `Launch` gains `grant: Option<String>`. `ClaudeCode::with_environment` sets
   `GRANT_ENV` from it; `strip_inherited` removes it first, so a session never
   inherits the caller's grant. Callers: ticket `launch` and the watch roots
   pass `None`; the drive's event run passes `<slug>/<id>` when the event has
   a ticket.
3. `claim` (`cli/programme.rs`) and `launch` (`cli/programme/launch.rs`): the
   tick-driven refusal also yields to `granted(slug, id)`, through one shared helper (`drive::permitted`: in a pass or granted) so the two sites cannot diverge.
4. Tests: an event run's environment carries the grant for its ticket only,
   and a ticket session's carries none (unit, `claude_code.rs`); a parked
   ticket on a `standing` map, relaunched by a process holding the grant,
   starts the ticket session, and the same command with another ticket's
   grant, or none, exits 8 (`programme_relaunch.rs`).
5. Help text of `claim`, `launch` and `relaunch` (`crates/relais/src/cli/mod.rs`) mentions the grant; the help assertion in `programme_claims.rs` keeps passing.
6. CHANGELOG line.

## Verification

Also pinned: a matching grant on a paused map, or with a live claim held by another session, is still refused; the resume path strips the grant; an event with no ticket gets no grant. Run `cargo test -p relais --test programme_relaunch`, `cargo test -p
greenlift-programme`, then the repository's checks.

## Code review

backend, lang:rust

<!-- panel: repos=relais -->
