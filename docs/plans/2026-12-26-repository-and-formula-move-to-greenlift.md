---
status: active
branch: prog/relais-modularise/urban-timber-repository-and-formula-move-to-greenlift
repos: [relais, homebrew-tap, relais-fabric]
adrs: [ADR-0076, ADR-0073, ADR-0080]
ticket: relais:relais-modularise/urban-timber-repository-and-formula-move-to-greenlift
---
# The repository and formula move to greenlift

## Goal

Step 3 of t34's order of the cut: a release built from the new name, the
formula installing it, and `relais-fabric` building. Create nothing at the old
name; no pointer release (ADR-0076).

## Picture

```
fredericrous/relais ──transfer──> greenharness/greenlift   (GitHub redirects the old URL)
release.yaml publish-tap ──> tap Formula/greenlift.rb (+ formula_renames relais -> greenlift,
                              Formula/relais.rb removed, same commit)
formula installs greenlift and a COPY named relais (never a symlink)
verify-brew: brew install fredericrous/tap/greenlift
PR CI `programmes` step: pinned greenlift 0.126.x release, from greenharness/greenlift
relais-fabric: RELAIS_VERSION pin still builds through the redirect (checked, not edited)
```

## Phases

1. **Transfer.** `gh api repos/fredericrous/relais/transfer` to `greenharness`,
   new name `greenlift`; secrets `TAP_DEPLOY_KEY` and `ATTEST_SIGNING_KEY`
   travel with the repository (checked after). No repository is created at the
   old name. Local `origin` is repointed.
2. **In the tree (this PR).** `fredericrous/relais` becomes
   `greenharness/greenlift` in `Cargo.toml`, README, installers, `bump-tap.py`,
   workflows. `packaging/homebrew/greenlift.rb` is the formula's source (greengate's
   pattern): `bin.install "greenlift"` plus a copied `relais`; its caveats name
   `greenlift migrate`. `publish-tap` and `verify-brew` are turned back on:
   publish copies the formula, bumps it, records `relais -> greenlift` in
   `formula_renames.json`, removes `Formula/relais.rb`, one tap commit, never
   lowering the tap. The PR CI `programmes` step is repinned from relais 0.125.0
   to greenlift 0.126.1 (sha from the published `SHA256SUMS`).
3. **Release** v0.126.2 (changelog section; the release workflow publishes the
   archives, then the tap). Read `conclusion` of the run, not `--exit-status`.
4. **Check.** `brew install fredericrous/tap/greenlift` on this machine's
   brew in a scratch prefix is not possible; `verify-brew` is the check (macOS
   runner). `relais-fabric`: clone, `scripts/conformance.sh`-level build of its
   pinned tag through the redirect; a leftover is filed for genial-violin.

## Risks

- The tap job writes the tap with a deploy key; a failed first publish leaves
  the old `relais.rb` in place (rename is in the same commit), so no half state.
- The old URL redirects only while nothing is created at the old name: none is.
- `brew` on this machine keeps relais 0.125.0 until raw-fabric.

## Code review

backend, platform
