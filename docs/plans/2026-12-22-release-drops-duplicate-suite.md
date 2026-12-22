---
status: done
branch: prog/follow-ups/f342-relais-reuse-and-release-guard
repos: [relais, decisions]
adrs: [ADR-0041, ADR-0110, ADR-0111]
ticket: decisions:follow-ups/f342-relais-reuse-and-release-guard
plan-id: p-01MAE6ZS8PY74EDHADA7AZXV80
---
# A relais release stops re-running the suite

## Review panel
👉 **Decide:** none; the programme's approval covers this ticket.
📍 2 repos · 3 phases · next: Phase 1. Panel: backend, platform (sonnet), codex (gpt-6-astra).
**Changed by review:** dry run must log the pass line; rollback added; audit corrected.
**Verdicts:** 3 approve-with-changes, then backend approve; 2 carried; words 727 → 898 (×1.24); remove 1, merge 0.
📄 Full reviews: [reviews](2026-12-22-release-drops-duplicate-suite.reviews.md)

## Picture

```
 today
 tag -> guard -+-> suite again --+
               +-> platforms ----+-> publish
               +-> build, audit -+

 after this plan
 tag -> guard -+-> platforms ----+-> publish
               +-> build, audit -+

 platforms: main's `test` passed on 3 OSes, each tree signed
```

A tag used to run the suite a second time; after this plan it only reads
the proof main already made.

## Goal

The relais release publishes on the evidence main made for the tagged
commit, without running `cargo test` again (ADR-0041:
`release.prerequisite-evidence`, "refuses ... rather than re-running their
suites"). It closes follow-up f342, whose other two parts are ruled out
below.

## Non-goals

- **No `reuse` on the `test` legs.** `ci.pr-proof-reuse` (ADR-0110) is for
  `maintenance` repositories, and relais has declared `rnd` since eedfa1e16
  (2026-12-14). Its pull requests still run the macOS leg today, so reuse
  would work technically; it is out because the ADR excludes `rnd`, and
  rnd-ci-rollout t03 removes those legs. Reopen if relais returns to
  `maintenance`. The mode does not change here.
- **No `@version-exempt`.** An `rnd` repository may take the version route,
  but it would never match here: every release bump checked (v0.112.0 to
  v0.115.0) deletes `changes/*.md`, and the version form keeps every path
  but version fields and the root `CHANGELOG.md`. relais also has no
  greensummit-inputs spec.
- No change to `ci.yaml`, `scripts/ci-release-platforms.sh` or the `test`
  legs' signing.

## Code review
- relais: backend, platform
- decisions: none — markdown only

## Behaviour

A `v*` tag runs `guard`, `platforms`, `build`, `audit`, then `publish`,
`publish-tap` and `verify-brew`. No job runs `cargo test`. `publish` needs
`[guard, platforms, build, audit]`.

One visible difference: a dry run (`workflow_dispatch`) on a commit main
never tested now only warns from `platforms`, with no suite run behind it.
It publishes nothing either way.

## Why the old job can go now

The ticket asks for a report-only guard for one release, then the removal.
The guard already exists as `platforms` and is past that stage: it has
required the signed attestation (`ATTEST_CHECK=1`) and blocked since
2026-11-01 (f3091f17b, relais#374).

Across the 68 release runs since 2026-11-10, the guard passed while the
suite failed twice, both on attempt 1, and attempt 2 passed on the same
commit and shipped it. v0.111.0 (run 49063059216) was a flaky test helper
(ETXTBSY, 4ce285101). v0.106.0 (run 47963976528) exposed a real
intermittent race in `programme wait` (follow-up f71, fixed). So the second
run can surface an intermittent fault; it did not stop one from shipping.

ADR-0040 does not apply: no test is deleted, only a second execution of the
suite.

## Partial audit of version and CHANGELOG reads

| Test | Reads | Only a half bump breaks it |
|---|---|---|
| `crates/relais/src/lib.rs` `the_routing_crate_stamps_the_version_relais_reports` | relais and routing's `CARGO_PKG_VERSION` | yes: compares those two crates |
| `crates/relais/src/install/plugin.rs` `manifest["version"] == version()` | `plugin.json` | yes, but `plugin.json` would need `@version-files` |
| `crates/relais/src/doctor/hooks.rs` `the_plugin_is_ok_when_enabled_at_this_relais_version` | `version()` | yes: built from the same value |
| `crates/relais/tests/it/plugin_install.rs` | `CARGO_PKG_VERSION`, installed manifests, a `0.0.1` stale fixture | no: assumes the version is never `0.0.1` |

No direct test read of `CHANGELOG.md` or `changes/` was found. This clears
nothing for `@version-exempt`: fixtures also stamp the version
(`greenlift-routing/src/learn/fixtures.rs`, `relais/src/runner/tests/mod.rs`).
Reopening the route needs a full audit, indirect reads included.

## Measurement

`gh api`, `ci.yaml` pushes to main, 2026-12-08 to 2026-12-21: 483 pushes
(241.5 a week); `test (macos-latest)` 7289 minutes in 483 legs, 3644 a
week; 0 reused legs. Nothing here changes that figure. The saving is one
Ubuntu job of about 7 minutes per release.

## Phases

- [x] Phase 1 — delete the `test` job, drop it from `publish.needs`, keep the
  audit job's comment with `audit`, and rewrite the comment above
  `publish.needs` ("`test` as well as `build`") to name `platforms`: `.github/workflows/release.yaml`,
  `scripts/test_ci_platform.py` (a test holds that wiring, from review),
  `README.md`
- [x] Phase 2 — after the merge and main's `sign`, a dry run of the release
  on `main`, whose head sha is recorded and contains the merge, logs
  `passed test on macOS, Ubuntu and Windows on main` in `platforms` (a
  dry-run warning is a failed check, even though the job is green) and
  `publish` reaches its checksums:
  `.github/workflows/release.yaml` (read, not edited)
- [x] Phase 3 — in decisions, close f342 and record Phase 4's outcome:
  `docs/programmes/follow-ups/f342-relais-reuse-and-release-guard.md` (its
  Resolution says why "a main push reuses a named pull-request leg" is
  ruled out; no map edit, a ticket writes only its own file),
  `docs/plans/2026-12-13-ci-reuses-pr-and-version-proof.md`

## Verification

| Input | Expected | Actual |
|---|---|---|
| `actionlint .github/workflows/release.yaml` | no new finding | SC2035 and SC2129 only, both on the base file too |
| `python3 scripts/test_ci_platform.py` | passes; an unsigned `x86_64-windows` leg is refused by name | 24 tests OK; with `platforms` removed from `publish.needs` the new test fails |
| `grep -n 'needs:' release.yaml` | no `test` | `publish`: `[guard, platforms, build, audit]` |

Phase 2's dry run runs after the merge and is reported in f342: its
`platforms` log must say the head sha `passed test on macOS, Ubuntu and
Windows on main` with no dry-run warning, and `publish` must reach its
checksums.

Observed 2026-12-22, run 51004548787 on head `7c307c7f` (the merge):
`passed test on macOS, Ubuntu and Windows on main`, no dry-run warning, no
suite job, six targets checksummed, nothing published. f342 is closed in
decisions#1097.

## Rollback

`git revert` of this PR's merge, landed through a PR, restores the `test`
job for later tags only. A tag already pushed runs the workflow file of its
own commit and is never moved; a fix there takes the next version. No data
is written that a revert would lose.

## Decision log

- 2026-12-22 — reuse ruled out by mode, version route by the fragments,
  the old job removed in one PR: decided-by: agent (ADR-0080).
- 2026-12-22 — the decisions pack refresh (`.adr/packs/decisions.pack`,
  `HEADS.md`) rides this branch (`guidance.generated-block-rides-the-change`).

## Implementation review

- implementation-review (opus): approve-with-changes, then delta the same; plan record, Phase 1 tick, pack line fixed; 105k+41k, 70 s.
- code-review backend (sonnet): approve-with-changes, then approve; wiring test added, README reworded; 75k+27k, 137 s.
- code-review platform (sonnet): approve, no findings; 72k, 86 s.

<!-- panel: repos=relais,decisions reviewers=backend,platform,codex body-sha=a500a0c6ea1a -->
