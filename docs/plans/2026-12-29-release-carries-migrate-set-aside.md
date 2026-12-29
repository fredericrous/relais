---
status: done
branch: prog/relais-modularise/humid-kite-a-release-carries-the-migrate-set-aside-and-raw
repos: [relais]
adrs: []
ticket: relais:relais-modularise/humid-kite-a-release-carries-the-migrate-set-aside-and-raw
plan-id: p-01MB0RQ5XKAK7XH3NGDPF4ZBMG
---
# v0.129.0 carries migrate's set-aside; raw-fabric says so

## Review panel

👉 **Decide:** none — a programme ticket; the map's approval covers it.
**Changed by review:** humid-kite closes only after the release is verified; the runbook checks the version and migrate's exit; a failure path.
📍 relais · 2 phases · 2 releases · next: Phase 1: release commit and runbook. Panel: backend, lang:rust, platform, tui, unix; codex (high).
**Verdicts:** 3 approve, 2 approve-with-changes; 2 carried (tui split, codex wording); words 429 → 639 (×1.49, growth decided-by: agent (ADR-0080), each addition protects the runbook reader or the release).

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
  humid-kite release handoff
```

The left column is the release-preparation pull request; the right follows
its merge. A documentation follow-up closes humid-kite only after release
verification succeeds, with nothing changed on this machine.

## Phases

- [x] Phase 1 — the release commit and the runbook:
  `changes/migrate-sets-aside-stray-state.md`, `CHANGELOG.md`,
  `Cargo.toml`, `Cargo.lock`, `claude-plugin/.claude-plugin/plugin.json`,
  `docs/programmes/relais-modularise/raw-fabric-this-machine-switches-to-greenlift.md`,
  `docs/programmes/relais-modularise/humid-kite-a-release-carries-the-migrate-set-aside-and-raw.md`
- [x] Phase 2 — tag `v0.129.0` on the merge commit, verify the release, then close humid-kite:
  `.github/workflows/release.yaml` (read, not changed),
  `docs/programmes/relais-modularise/humid-kite-a-release-carries-the-migrate-set-aside-and-raw.md`

## Steps

### Phase 1: the release commit and the runbook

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
   lock or other content); the `mv ~/.local/state/greenlift …` line goes, and
   `greenlift --version   # must be 0.129.0 or later` follows `brew install`;
   the `held:` line no longer waits on deep-prism, and names v0.129.0.
   Both `greenlift migrate` lines in the command block gain `; echo "exit $?"`,
   with a comment that any exit but 0 stops the switch (3: refused, 1: a step
   failed).
   Point 3 leaves the "Not ready yet" list ("Three things" becomes "Two
   things") and its text moves below that list, since the release lands with it.
4. Keep humid-kite `status = "open"`; add a Handoff stating that the
   release is prepared and Phase 2 publication and verification remain.

Verify: `cargo audit` (release.yaml refuses a vulnerable tree), `cargo build` (lock follows), `make check` or the repository's
pre-push gate through `amont land`, `relais programme check
docs/programmes/relais-modularise`. Also: `CHANGELOG.md`'s `## v0.129.0`
section has the set-aside entry; `changes/` holds only `.gitkeep`;
`greenlift --version` from the built tree prints 0.129.0; raw-fabric has no
`mv ~/.local/state/greenlift` line and names `before-migrate` and v0.129.0.

### Phase 2: tag and verify (after merge)

1. `merge-when-green` merges the PR; take its merge commit, check it is on
   `origin/main`'s first-parent line and contains `32a8e02`, and that
   `git ls-tree --name-only <merge> changes/` lists only `.gitkeep`; if not,
   collect the late fragments in a follow-up PR and tag its merge commit.
2. `git tag v0.129.0 <merge>`, then `amont land --tag v0.129.0`.
3. Watch `release.yaml` to `conclusion: success`; check the GitHub release
   has its six archives and the tap's `Formula/greenlift.rb` reads 0.129.0.
4. On failure, keep humid-kite open and rerun the failed jobs. If a fix
   needs a commit, never move the tag: release v0.129.1 and, in that PR,
   correct the version named in raw-fabric and humid-kite's Handoff.
5. Only after step 3 succeeds for the release actually shipped, merge a
   documentation follow-up adding humid-kite's Resolution and `gist:`,
   removing its pending-release Handoff, and setting `status = "closed"`.

## Non-goals

- No code change: #1598 is released as merged.
- Nothing runs on this machine: no `greenlift migrate`, no brew switch.
- raw-fabric's other points and its `blocked_by` stay as they are.

## Code review

- relais: backend (lang:rust, unix, tui left out: no source file changes, a version string only)

## Verification

| check | expected | observed |
|---|---|---|
| `cargo audit -q` | exit 0 | exit 0, no vulnerability line |
| `cargo build --bin greenlift`, `./target/debug/greenlift --version` | 0.129.0 | `greenlift 0.129.0`; `Cargo.lock` workspace entries at 0.129.0 |
| `grep -n '^## v0.129.0' CHANGELOG.md` | one heading, set-aside entry | line 11, with the `migrate` set-aside paragraph and the five collected fragments |
| `ls -a changes` | only `.gitkeep` | only `.gitkeep`  (after the rebase on `7cde9ef`, `renew-claims-no-peers-row.md` folded into `## v0.129.0` by hand) |
| raw-fabric | no `mv ~/.local/state/greenlift`, names `before-migrate` and v0.129.0 | as expected; the dry run, the migrate and the rest are three blocks, each gated on `exit 0` |
| `relais programme check docs/programmes/relais-modularise` | exit 0 | exit 0 (one warning, on jazzy-copper, unrelated) |
| commit gate (greengate pre-commit) | pass | 29 checks passed |
| Phase 2: merge #1606 | first-parent, contains `32a8e02`, `changes/` only `.gitkeep` | `f1673c8`: all three hold |
| `amont land --tag v0.129.0` | exit 0 | `landed … v0.129.0`, from a worktree detached at the tag (the audit gate refuses another checkout) |
| release run 52514793577 | `success`, brew install job run | `success`, all 13 jobs |
| `gh release view v0.129.0` | six archives, `SHA256SUMS` | as expected |
| tap `Formula/greenlift.rb` | `version "0.129.0"` | `version "0.129.0"` |
| humid-kite closed | this follow-up | Resolution written, `status = "closed"` |

## Implementation review

- implementation-review (opus): approve-with-changes; fixed: Verification recorded, "do not move it by hand unless" wording, exit 1 resumes.
- code-review-backend (sonnet): approve-with-changes; fixed: the dry run is its own block, gated before `migrate`.
- Deltas: both approve on the fixes, and again on the rebase's hand-folded fragment.

## Full reviews (reference)

- backend (sonnet): round 1 approve-with-changes (4: release-before-runbook
  failure path and version check, Not-ready-yet list, late fragments,
  observable Verify); round 2 approve; after Codex approve. ~40k tok.
- lang:rust (sonnet): round 1 approve-with-changes (failure path, list,
  CHANGELOG heading); round 2 approve; after Codex approve-with-changes
  (a `held:` Handoff line, rejected: this session's claim covers Phase 2,
  and a hold would block the relaunch a dead session needs). ~45k tok.
- platform (sonnet): round 1 approve-with-changes (version gate, failure
  path, `cargo audit`); round 2 approve; after Codex approve. ~37k tok.
- tui (sonnet): round 1 approve-with-changes (list, split the block after
  migrate, version check); round 2 and after Codex: the split, carried into
  implementation. ~34k tok.
- unix (sonnet): round 1 approve-with-changes (migrate exit check, list);
  round 2 approve; after Codex approve. ~41k tok.
- codex (high effort): approve-with-changes. high: humid-kite closed before
  its release exists, applied (closure moves to a follow-up PR after
  verification). low: runbook overstates the refusal cases (unreadable state
  also refuses), carried into implementation.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,platform,tui,unix body-sha=5e7d28252f69 -->
