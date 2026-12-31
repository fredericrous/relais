---
status: active
branch: prog/fleet-orchestrator/sheer-belfry-killedintheinstall-points-home-at-the-temporary
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/sheer-belfry-killedintheinstall-points-home-at-the-temporary
---
# KilledInTheInstall points HOME at the temporary home

## Goal

`KilledInTheInstall` (`scripts/test_greenlift_cutover.py`) patches `PATH` to
its fakes but leaves `HOME` real, so a command the test does not fake could
act on the real `~/.claude`. Patch `HOME` to the temporary home as well.

## Change

In `KilledInTheInstall.home`, the `patch.dict(os.environ, ...)` also sets
`"HOME": str(home)`. Test-only; no product code changes.

## Phases

- [ ] Phase 1: the patch; `python3 -m unittest scripts.test_greenlift_cutover`
  stays green (24 tests); close the ticket with a Resolution.
