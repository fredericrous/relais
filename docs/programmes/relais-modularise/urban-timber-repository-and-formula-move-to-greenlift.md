+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["super-bolt-relais-is-greenlift-in-the-tree"]
repos = ["relais", "homebrew-tap", "relais-fabric"]
+++
# Repository and formula move to greenlift

## Question

Transfer the repository to `greenharness/greenlift`, move the release pipeline, installers and formula, and check the `relais-fabric` build, which pins a public tag and clones by URL. Create nothing at the old name; no pointer release (ADR-0076).

## Look at

- Step 3 of the order of the cut in [t34](t34-chart-tool-rename-window.md); the surfaces and both spellings are its table.

## Answer looks like

- A release built from the new name, the formula installing it, and `relais-fabric` building.

## From super-bolt

- Turn `publish-tap` and `verify-brew` back on (the tap job is off until the formula moves).
- Ship the `relais` binary copy in the formula: a copy, never a symlink.
- Repin the PR CI's `programmes` step from relais 0.125.0 to a greenlift release.

## Resolution

gist: the repository is `greenharness/greenlift`, v0.126.2 was built and published from it, the tap carries `Formula/greenlift.rb` (installs `greenlift` and a copied `relais`), `verify-brew` installed it, and `relais-fabric` still fetches its pinned tag.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/relais-modularise/urban-timber-repository-and-formula-move-to-greenlift.md

Plan: [2026-12-26-repository-and-formula-move-to-greenlift](../../plans/2026-12-26-repository-and-formula-move-to-greenlift.md). PR #1489.

- **Transfer**: `fredericrous/relais` moved to `greenharness/greenlift` (both secrets, `TAP_DEPLOY_KEY` and `ATTEST_SIGNING_KEY`, travelled). Nothing exists at the old name. GitHub redirects git, releases and `uses:`: a rerun of greenbelay's CI after the transfer resolved `fredericrous/relais/.github/actions/main-tests@<sha>`, so the plan's consumer repoint was dropped (left to yellow-sail).
- **Release**: v0.126.2 (run conclusion `success`, all jobs): six archives and `SHA256SUMS`; `publish-tap` and `verify-brew` are on again, tag-only, with a never-lower guard (`scripts/release_order.py`, tested in CI). The tap commit `4af649a` adds only `Formula/greenlift.rb`; `Formula/relais.rb` and `formula_renames.json` are untouched, so no `brew update` moves a machine before its state is migrated. The PR CI's `programmes` step is pinned to greenlift 0.126.1.
- **Formula**: `packaging/homebrew/greenlift.rb` installs `greenlift` and a copy (never a symlink) named `relais`, conflicts with the `relais` formula, and its test requires equal `--version` output from both names.
- **Found and fixed on the way**: a `relais hook` run by a machine's old settings reaches the new binary before `greenlift migrate` and created `~/.local/state/greenlift`, which made `migrate` refuse. The hook journal now skips that case; migrate's refusals print commands that work with the `relais` copy (`GREENLIFT_STATE_DIR="<old>" greenlift orchestrator stop`); integration test `migrate_after_brew` runs hook, refusal, stop and migrate.
- **relais-fabric**: `cargo fetch --locked` of its main with an empty `CARGO_HOME` fetched `https://github.com/fredericrous/relais` through the redirect (exit 0). Its daily `bump.yaml` will fail on v0.126.x, since `private-relais.sh` hardcodes `crates/relais`: left to genial-violin.
- **raw-fabric** now names the tap steps (rename entry, `relais.rb` removal, uninstall before install) and lists `homebrew-tap` in `repos`.
- Main's CI went red on `a_released_parked_ticket_starts_on_its_due_date_not_before` (also on b314dc1d, before this PR) and green on rerun: a flake, reported under leftovers.
