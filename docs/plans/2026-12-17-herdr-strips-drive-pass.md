---
ticket: relais:follow-ups/f184-herdr-spawn-strips-drive-pass-variable
status: open
---
# The herdr spawn strips `RELAIS_DRIVE_PASS`

## Goal
A pane herdr spawns (viewer panes, reap) must not carry `RELAIS_DRIVE_PASS`,
so a hand `claim` typed there is refused as tick-driven work is. The pass's
own `claim` and `launch` children keep it.

## Change
- `Cli::call` in `crates/greenlift-programme/src/programme/herdr.rs`: the
  `herdr` child (which may start the server whose panes inherit its
  environment) runs with `drive::PASS_ENV` removed.
- Test: the herdr command lists `PASS_ENV` as removed (`get_envs`).

## Code review
backend
