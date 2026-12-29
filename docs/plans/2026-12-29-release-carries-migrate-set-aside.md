---
status: active
branch: prog/relais-modularise/humid-kite-a-release-carries-the-migrate-set-aside-and-raw
repos: [relais]
adrs: []
ticket: relais:relais-modularise/humid-kite-a-release-carries-the-migrate-set-aside-and-raw
---
# v0.129.0 carries migrate's set-aside; raw-fabric says so

## Review panel

👉 **Decide:** none — a programme ticket; the map's approval covers it.

## Goal

deep-prism (#1598, merge `32a8e02`) made `greenlift migrate` set aside a
stray `~/.local/state/greenlift` that holds only empty, unheld drive locks
and a schema-only ledger. No release carries it (v0.128.0 predates it). Cut
v0.129.0 from main with it, and make raw-fabric's runbook rely on it instead
of moving the directory by hand. Nothing on this machine changes.

## Picture

```
PR (this branch)                    after merge
  plan                              tag v0.129.0 on the merge commit
  changes/ fragment for #1598  -->  release.yaml: guard, build, publish,
  bump 0.128.0 -> 0.129.0           tap bump (Formula/greenlift.rb)
  CHANGELOG ## v0.129.0             verify: release assets, tap version
  raw-fabric runbook edit
  humid-kite Resolution
```

## Phase 1: the release commit and the runbook

1. Add `changes/migrate-sets-aside-stray-state.md`: one paragraph on what
   an upgrader gets from #1598 (the fragment that change did not carry).
2. `amont changelog collect 0.129.0`, then bump `[workspace.package]
   version` in `Cargo.toml`, the `Cargo.lock` workspace entries (through
   `cargo metadata`/`cargo build`), and `claude-plugin/.claude-plugin/plugin.json`
   to 0.129.0, as v0.128.0 did (`13e7219`).
3. raw-fabric (`docs/programmes/relais-modularise/raw-fabric-…md`): point 3
   of "Checked on this machine, 2026-12-27" says `greenlift migrate` from
   v0.129.0 sets the stray directory aside itself as
   `~/.local/state/greenlift.before-migrate[-n]` (refusing only on a held
   lock or other content); the `mv ~/.local/state/greenlift …` line goes;
   the `held:` line no longer waits on deep-prism, and names v0.129.0.
   The point stays out of "Not ready yet" since the release lands with it.
4. humid-kite's Resolution, `status = "closed"`, `gist:`.

Verify: `cargo build` (lock follows), `make check` or the repository's
pre-push gate through `amont land`, `relais programme check
docs/programmes/relais-modularise`.

## Phase 2: tag and verify (after merge)

1. `merge-when-green` merges the PR; take its merge commit, check it is on
   `origin/main`'s first-parent line and contains `32a8e02`.
2. `git tag v0.129.0 <merge>`, then `amont land --tag v0.129.0`.
3. Watch `release.yaml` to `conclusion: success`; check the GitHub release
   has its six archives and the tap's `Formula/greenlift.rb` reads 0.129.0.

## Code review

backend
