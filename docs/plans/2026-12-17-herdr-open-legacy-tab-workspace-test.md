---
status: approved
branch: prog/follow-ups/f180-herdr-open-legacy-tab-workspace-test
repos: [relais]
ticket: relais:follow-ups/f180-herdr-open-legacy-tab-workspace-test
plan-id: p-01MA1545VXE1446SPG5S7DEB9R
---
# A herdr test that fails when `open` reads the wrong workspace's tabs

## Review panel

Decide: none — approve, test-only. Panel: backend, lang:rust (sonnet); both approve-with-changes, applied.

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

## Verification

- Mutation: `workspace_named(&workspaces, WORKSPACE)` swapped for `space` in
  `open`: `a_same_named_tab_in_another_workspace_is_not_the_legacy_pane` and
  the older `a_session_shown_in_the_old_workspace_keeps_its_pane` fail;
  reverted, all pass. The legacy lookup still costs two calls.

## Code review

- relais: none — confined to the `#[cfg(test)]` module of `herdr.rs`; the mutation check covers the fake's filtering

<!-- panel: repos=relais -->
