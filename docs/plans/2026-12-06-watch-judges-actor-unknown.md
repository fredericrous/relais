---
status: in-progress
branch: prog/agents-many-nodes/an-t49-watch-judges-actor-unknown
repos: [relais]
ticket: homelab:agents-many-nodes/an-t49-watch-judges-actor-unknown
---
# Watch judges a cluster actor unknown, never dead

## Change

- `LaunchRecord.actor` (serde default false) and `resume`, set by `relais programme launch --actor` or when `RELAIS_LAUNCHER` is set (the actor path starts the session through that program); `resume` comes from `RELAIS_LAUNCHER_RESUME` (`{session}` replaced), with no default since `claude --resume` finds no transcript on the Mac. A launch refuses when an actor's record is not written; `watch` stops with an error when a record is unreadable.
- `watch::Evidence.actor`, read from `launches/*.launch.json`; `judge` turns `dead` into `unknown` for an actor (a found process still reads alive or silent).
- `watch` JSON row: `actor: true` and, when unknown, `resume` (the recorded command, else null); one stderr line per unknown actor.
- `--end-dead` acts only on `dead`, so it frees nothing for an actor.

## Verification

Unit test in `watch.rs` (judge) and `programme_watch.rs` (a killed registry entry reads `dead` without the record, `unknown` with it; `--end-dead` leaves the claim).
