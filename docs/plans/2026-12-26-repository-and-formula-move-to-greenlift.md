---
status: active
branch: prog/relais-modularise/urban-timber-repository-and-formula-move-to-greenlift
repos: [relais, homebrew-tap, relais-fabric]
adrs: [ADR-0076, ADR-0073, ADR-0080]
ticket: relais:relais-modularise/urban-timber-repository-and-formula-move-to-greenlift
plan-id: p-01MASQK2DJ5A38H7FZFHNAT34G
---
# The repository and formula move to greenlift

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais, homebrew-tap, relais-fabric · 3 phases · next: Phase 1. Panel: architect, backend, lang:rust, platform, po, tui, unix (sonnet).
**Changed by review:** no rename entry or `relais.rb` removal until raw-fabric; consumer `uses:` repoints; staged-index tap push and never-lower guard.
**Verdicts:** round 1 6 approve-with-changes, tui rework; round 2 all approve-with-changes; words 377 → 801.

## Goal

Step 3 of t34's order of the cut: a release built from the new name, the
formula installing it, and `relais-fabric` building. Create nothing at the old
name; no pointer release (ADR-0076).

## Picture

```
 +----------------------+  transfer   +------------------------+
 | fredericrous/relais  |------------>| greenharness/greenlift |
 +----------------------+  (redirect) +-----------+------------+
                                                  | release
                                                  v
 +--------------------------+  publish-tap  +-------------------+
 | tap Formula/greenlift.rb |<--------------| archives, v0.126.2|
 | no rename entry yet       |              +-------------------+
 +------------+-------------+
              | brew install: greenlift + a copy named relais
              v
        verify-brew (macOS)
```

The repository moves first, the release is built under the new name, and its
publish job writes the formula that `verify-brew` then installs.



## Phase 1: Transfer

Files: none. `gh api --method POST repos/fredericrous/relais/transfer
-f new_owner=greenharness -f new_name=greenlift` (asynchronous, 202: poll
`gh api repos/greenharness/greenlift` with a bounded retry before any next
step). Check `gh secret list -R greenharness/greenlift` shows
`TAP_DEPLOY_KEY` and `ATTEST_SIGNING_KEY`. Nothing is created at the old
name. Local `origin` is repointed. The panel expected Actions not to
redirect `uses:`; the evidence says it does: after the transfer a rerun of
greenbelay's CI resolved `fredericrous/relais/.github/actions/main-tests@<sha>`
through the redirect. The consumers' repoint is therefore not done here; it is
left to the fleet sweep (yellow-sail) and reported as a leftover.

## Phase 2: In the tree

Files: `.github/workflows/release.yaml`, `.github/workflows/ci.yaml`,
`.github/workflows/rerun-unstarted.yaml`, `scripts/bump-tap.py`,
`scripts/release_order.py`, `scripts/test_release_order.py` (own step in `ci.yaml`), `packaging/homebrew/greenlift.rb`,
`crates/greenlift/src/migrate/plan.rs` and its tests,
`install/install.sh`, `install/install.ps1`, `Cargo.toml`, `Cargo.lock`,
`claude-plugin/.claude-plugin/plugin.json`, `README.md`, `CHANGELOG.md`,
`docs/programmes/relais-modularise/raw-fabric-this-machine-switches-to-greenlift.md`.

- `fredericrous/relais` becomes `greenharness/greenlift` in `Cargo.toml`,
  README, installers, `bump-tap.py` and the workflows. The tap stays
  `fredericrous/homebrew-tap`.
- The formula's source is `packaging/homebrew/greenlift.rb` (greengate's
  pattern): `bin.install "greenlift"` plus a copied `relais`, and
  `conflicts_with "relais", because: "both install a relais binary"` so it cannot be installed over the old
  keg. The README gives an existing relais user the pre-install steps
  (`relais orchestrator stop`, then `brew uninstall relais`) and the caveats
  point to it. Caveats (lines under 80 columns): "Only if relais ran here,
  before any other greenlift command:", then on its own copy-pasteable line
  `GREENLIFT_STATE_DIR="$HOME/.local/state/relais" greenlift orchestrator stop`,
  then `greenlift migrate --dry-run`, `greenlift migrate`, `greenlift install`,
  restart sessions. `migrate`'s refusal in `migrate/plan.rs` prints the same
  stop command, and a test runs it on seeded relais state through to a
  successful `migrate`. Its `test` block runs `--version` on
  both names and requires equal output.
- On unmigrated relais state, `relais hook` and `greenlift hook` create nothing
  under `~/.local/state/greenlift`; a test proves it, with a guard if it fails.
- `publish-tap` and `verify-brew` are turned back on. Publish first reads
  the tap's current version (`greenlift.rb`; absent on the first publish, and `relais.rb`, at 0.89.0, is older anyway) and leaves the
  tap alone if it is higher (`release_order.py`, from greengate, with a test
  under `scripts/`); else it copies the formula, bumps it, writes
  `Formula/greenlift.rb`, stages `git add -A -- Formula` and decides with
  `git diff --cached --quiet`. It writes **no** `formula_renames.json` entry
  and leaves `Formula/relais.rb` alone: raw-fabric adds `relais -> greenlift`
  and removes `relais.rb` after `migrate`, so no `brew update` moves a machine
  early. `verify-brew` runs only when publish wrote the tap (its `current`
  output), installs `greenlift` and checks both binaries report
  the version.
- The PR CI `programmes` step is repinned from relais 0.125.0 to greenlift
  0.126.1 (sha from the published `SHA256SUMS`).
- Release bump v0.126.2 in the same PR (`CHANGELOG.md`, `Cargo.toml`,
  `Cargo.lock`, `plugin.json`). Release after merge; read the run's
  `conclusion`.

## Phase 3: Check

Files: none (read only in `relais-fabric`). `relais-fabric` builds its
pinned tag (v0.124.0) with an empty `CARGO_HOME`, so the fetch goes through
the redirect. Its daily `bump.yaml` will fail on v0.126.x before opening a PR, since
`private-relais.sh` cannot build it (it hardcodes `crates/relais`): a known break
left to genial-violin, and the old URL stays in its `[patch]` key until the
pin moves.

## Verification

| Check | Expected |
|---|---|
| secrets after transfer | both present |
| consumer CI after the transfer | `main-tests` resolves through the redirect (checked on greenbelay) |
| tap commit | adds `greenlift.rb`; `relais.rb` and renames untouched |
| `verify-brew` | `success`; `greenlift --version` equals `relais --version` |
| this machine | `brew update`; `relais --version` still 0.125.0 |
| fabric | pinned tag builds |

## Rollback

Tap: `git revert` the publish commit. A broken release is fixed forward
(v0.126.3); a tag is never moved. Transfer: transfer back, the old name stays
free because nothing is created there.

## Risks

- The tap write uses a deploy key; a failed first publish leaves no half
  state (one commit).
- Leftover for raw-fabric, written into its ticket in this PR (which gains
  `homebrew-tap` in `repos`): stop the orchestrator, uninstall relais before
  installing greenlift (`conflicts_with`), and after `migrate` add the rename
  entry, remove `Formula/relais.rb` and check `brew update && brew upgrade`
  from the old formula on seeded state.

## Code review

- relais: backend, platform
- homebrew-tap: platform
- relais-fabric: none — read only

<!-- panel: repos=relais,homebrew-tap,relais-fabric adds=ops,contract -->
