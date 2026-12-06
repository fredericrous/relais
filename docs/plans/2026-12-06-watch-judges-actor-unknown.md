---
status: in-progress
branch: prog/agents-many-nodes/an-t49-watch-judges-actor-unknown
repos: [relais]
ticket: homelab:agents-many-nodes/an-t49-watch-judges-actor-unknown
---
# Watch judges a cluster actor unknown, never dead

## Change

- `LaunchRecord.actor` (serde default false), set by `relais programme launch --actor`.
- `watch::Evidence.actor`, read from `launches/*.launch.json`; `judge` turns `dead` into `unknown` for an actor (a found process still reads alive or silent).
- `watch` JSON row: `actor: true` and, when unknown, `resume: claude --resume <session>`; one stderr line per unknown actor.
- `--end-dead` acts only on `dead`, so it frees nothing for an actor.

## Verification

Unit test in `watch.rs` (judge) and `programme_watch.rs` (a killed registry entry reads `dead` without the record, `unknown` with it; `--end-dead` leaves the claim).
