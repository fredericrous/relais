---
status: approved
branch: prog/follow-ups/f180-herdr-open-legacy-tab-workspace-test
repos: [relais]
ticket: relais:follow-ups/f180-herdr-open-legacy-tab-workspace-test
---
# A herdr test that fails when `open` reads the wrong workspace's tabs

## Goal

The legacy `<repo>/<slug>` lookup in `open` must read the tabs of the `relais`
workspace. The fake herdr ignores `--workspace`, so no test notices a lookup in
another workspace. Make the fake workspace-aware and pin both directions.

## Steps

1. `Fake` in `herdr.rs` tests gets a `scoped` flag: `tab list` and `pane list`
   answer only entries of the `--workspace` asked.
2. Two tests with the same tab label `homelab/agents` in `relais` (w1) and
   `homelab` (w3): the pane held in w1 is reused; the pane held only in w3 is
   not taken as the legacy pane.
3. Make the mistake once (look up in the repository's space) and watch red.

## Code review

- relais: none — test-only
