---
status: done
branch: prog/follow-ups/f81-greengate-6-15-1-npm-publish
repos: [relais, greengate]
adrs: []
ticket: relais:follow-ups/f81-greengate-6-15-1-npm-publish
plan-id: p-01M9JFC8V4SFGQ8FE7R2V5GQGQ
---
# Greengate 6.15.2 npm release

## Review panel

👉 **Decide:** none — approve if a version bump with no code change is enough for npm to accept the release.
📍 relais, greengate · 2 phases · 2 releases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex (gpt-6-astra).
**Changed by review:** the tagged merge commit is checked against its base before the tag; the retry rule names log lines and commands; every registry and the installed CLI are verified.
**Verdicts:** 2 approve, 2 approve-with-changes, codex approve-with-changes; 12 carried; words 682 → 953 (×1.40, verification fixes); remove 0, merge 1.
📄 Full reviews: [2026-12-11-greengate-6-15-2-npm-release.reviews.md](2026-12-11-greengate-6-15-2-npm-release.reviews.md)

## Picture

```
 v6.15.1 tag (run 48761681304)          v6.15.2 tag (this plan)
 -----------------------------          -----------------------------
 GitHub release    ok                   GitHub release    expected ok
 crates.io         ok                   crates.io         expected ok
 Homebrew tap      ok                   Homebrew tap      expected ok
 npm               FAILED               npm               expected ok
   linux-arm64-gnu@6.15.1:                every tarball carries 6.15.2,
   Sigstore logged it (409),              so each one is a new Sigstore
   npm never stored it                    entry

 npm `latest`: 6.15.0  ------------->   npm `latest`: 6.15.2
                                        (6.15.1 stays absent from npm)
```

The picture shows what the v6.15.1 tag published and what the v6.15.2 tag
is expected to publish, registry by registry.

## Goal

`@greenharness/greengate` and its platform packages exist on npm at a version
newer than 6.15.0. The v6.15.1 release published everywhere but npm, and its
workflow says no re-run can publish that version with provenance. This plan
cuts greengate 6.15.2, alone, with the same code as 6.15.1.

## Non-goals

- No change to greengate's code or to its release workflow. Whether the
  workflow should survive a Sigstore 500 without burning a version is a
  separate question; it is filed as a follow-up if this release shows the
  failure again.
- No publish of 6.15.1 to npm: that version stays absent there.
- No relais change beyond the ticket's Resolution.

## Code review

- relais: none — markdown only
- greengate: none — the diff is three version strings in `Cargo.toml` and `greenharness.toml`, the lockfile cargo rewrites from them, and one `CHANGELOG.md` section; the release workflow's guard job checks all three against the tag

## Behaviour

After the release, `npm view @greenharness/greengate version` prints `6.15.2`,
and each platform package the root package lists under `optionalDependencies`
answers `npm view <package>@6.15.2 version` with `6.15.2`. GitHub's latest
release, crates.io and the Homebrew tap name 6.15.2 too. The binaries behave as
6.15.1's do.

## Phases

- [x] Phase 1 — bump greengate to 6.15.2 on `chore/release-6-15-2`, as one release commit like #681: `Cargo.toml` (`[workspace.package] version` and the three `version =` beside a `path =`), `Cargo.lock` (rewritten by `cargo update --workspace --offline`), `greenharness.toml` (`[extension] version`), `CHANGELOG.md` (a hand-written section headed exactly `## v6.15.2`, under the empty `## Unreleased` and above `## v6.15.1`; its body says 6.15.2 carries 6.15.1's code and exists to publish to npm; greengate has no `changes/` directory at this commit). Push with `amont land`, merge on green.
- [x] Phase 2 — record the release PR's exact merge SHA. Before tagging, compare that SHA against the inspected base `448b12de`: require changes only to `Cargo.toml`, `Cargo.lock`, `greenharness.toml`, and `CHANGELOG.md`, containing only the planned version bump and release notes; repeat the lockfile comparison below against that SHA. Hold the ticket on any unexpected change. Tag that verified merge SHA `v6.15.2` and push it with `amont land --tag v6.15.2` (the `tag-release` skill, steps 0 to 6); watch the release run to its conclusion and read one `name: conclusion` line per job (`gh run view <run> --json jobs --jq '.jobs[] | "\(.name): \(.conclusion)"'`). The run and the npm answers are recorded in `docs/plans/2026-12-11-greengate-6-15-2-npm-release.md` (relais); no greengate file changes. In the same relais PR, `docs/programmes/follow-ups/f81-greengate-6-15-1-npm-publish.md` gets its Resolution, naming the version, the run and the npm answers.

If the `publish to npm` job fails again, read its error lines with
`gh run view <run> --log-failed | grep '::error::'`, and list which
`@6.15.2` packages npm holds. A line saying "Sigstore already logs this exact
tarball (409)" or "no trusted publisher matches" means no re-run helps: the
ticket is held with the run's evidence, and no third version is cut by this
plan. The ticket is held too when the root package is on npm and a platform
package is missing; nothing is unpublished or deprecated. Any other failure is
re-run once with `gh run rerun <run> --failed`.

## Decision log

- 2026-12-11 — the release goes alone, because the only greengate change in flight (host-slot-admission's slot run ticket) is still being written, and npm has been one version behind since this morning.
- 2026-12-11 — the greengate branch carries a pointer to this plan and no review profile, because the bump is mechanical and the release guard already compares every version file with the tag.

- 2026-12-11 — the greengate branch carries one path beyond the four of Phase 2's check: its pointer plan under `docs/plans/`, which worktree-task requires and which no crate, npm package or release asset ships. Phase 2's comparison expects those five paths.
- 2026-12-11 — the Code review line for greengate says "three version strings"; the diff has five (four in `Cargo.toml`, one in `greenharness.toml`), as Phase 1 says. The line stays as reviewed, because it is inside the panel's body-sha (implementation review, low).
- 2026-12-11 — greengate's vendored decisions pack is one revision behind and is not refreshed on the release branch, because the tagged commit must differ from 6.15.1 only by the release files; the next greengate branch carries the refresh.

- 2026-12-11 — the tag `v6.15.2` is on the release PR's head `7018659b`, not on the merge commit `19d06347`, because greengate #684 (`slot run --detach`, a feature) merged to main while the release PR's checks ran. The merge commit holds that feature; the PR head holds 6.15.1's code plus the bump, which is what this plan and the changelog section promise, and it is the tree the review and CI read. The head is an ancestor of main. The feature ships as 6.16.0 (host-slot-admission's release ticket), which waits for this release run.

## Verification

- Phase 1: `grep -nF '6.15.1' Cargo.toml Cargo.lock greenharness.toml` in the release worktree → no output, exit 1; `git diff --name-only 448b12de` → exactly `CHANGELOG.md`, `Cargo.lock`, `Cargo.toml`, and `greenharness.toml`; compare TOML parsed from `git show 448b12de:Cargo.lock` with the release lockfile → only `greengate`, `greengate-fleet`, `greengate-runtime`, `greenharness-quiet`, and `greenharness-slots` change version from `6.15.1` to `6.15.2`, with all other parsed data identical; `cargo metadata --locked --offline >/dev/null` and `cargo check --workspace --locked --offline` → exit 0; the guard's three comparisons run by hand against `6.15.2` → all equal → observed 2026-12-11 on greengate 8ca451de: the grep printed nothing and exited 1; `git diff --name-only 448b12de` listed the four files plus the pointer plan `docs/plans/2026-12-11-greengate-6-15-2-npm-release.md`; the parsed lockfiles differ only in the version of `greengate`, `greengate-fleet`, `greengate-runtime`, `greenharness-quiet` and `greenharness-slots`, 6.15.1 to 6.15.2; `cargo metadata` exit 0; `cargo check` exit 0 (`Finished dev profile in 1m 10s`); `Cargo.toml` line 25 and `greenharness.toml` line 13 read `version = "6.15.2"`, and `CHANGELOG.md` line 11 is `## v6.15.2`
- Phase 2: `gh run view <run> --json conclusion,jobs --jq '.conclusion, (.jobs[] | select(.name=="publish to npm") | .conclusion)'` → `success` twice → run 48784064710 printed `success` twice; all 15 jobs `success`
- Phase 2: `npm view @greenharness/greengate version` → `6.15.2`; for each name in `npm view @greenharness/greengate@6.15.2 optionalDependencies --json | jq -r 'keys[]'`, `npm view <name>@6.15.2 version` → `6.15.2`, an E404 retried up to 10 times 30 s apart (registry lag) before it counts as a failure → `6.15.2` for the root (the registry answered a stale `6.15.0`, not an E404, for about two minutes after the job; retried 3 times under the same bound), and `6.15.2` with exit 0 for the six names `darwin-arm64`, `darwin-x64`, `linux-arm64-gnu`, `linux-x64-gnu`, `linux-x64-musl`, `win32-x64`
- Phase 2: in an empty directory, `npm install @greenharness/greengate@6.15.2` then `npm audit signatures` → every package verified, with attestations; run `./node_modules/.bin/greengate --version` from that directory → exit 0 and exactly `greengate 6.15.2` → `added 2 packages`; `2 packages have verified registry signatures`, `2 packages have verified attestations`; `greengate 6.15.2`, exit 0
- Phase 2: `gh release view v6.15.2 --repo greenharness/greengate --json tagName,body` → the tag and the new section as its notes; `cargo search greengate` → `6.15.2`; the `brew can install what was published` job → `success` → tag `v6.15.2`, body opening `No code change: 6.15.2 carries 6.15.1's code`, and it is the repository's latest release; `greengate = "6.15.2"`; the brew job `success`
- Phase 2: `relais programme check docs/programmes/follow-ups` → exit 0 → exit 0, no output
- Phase 2, before the tag: `git diff --name-only 19d06347^1 19d06347` (the merge, first parent `73a9e6fb`, main after #684) and `git diff --name-only 448b12de 7018659b` (the tagged PR head) → both list `CHANGELOG.md`, `Cargo.lock`, `Cargo.toml`, `greenharness.toml` and the pointer plan; `7018659b` is an ancestor of `origin/main`; its lockfile is the one Phase 1 compared → observed 2026-12-11: both commands printed those five paths; `git merge-base --is-ancestor 7018659b origin/main` exit 0; `git diff 8ca451de 7018659b -- Cargo.lock Cargo.toml greenharness.toml CHANGELOG.md` printed nothing (the tagged commit adds only the pointer plan's closing commit to the one Phase 1 checked); `git ls-remote --tags origin v6.15.2` and the run's `headSha` both give `7018659b`.
- Phase 2: `npm view @greenharness/greengate@6.15.1 version` → E404, exit 1: 6.15.1 is absent from npm.

## Outcome

Greengate 6.15.2 shipped to npm, GitHub, crates.io and the Homebrew tap from one green run, with no retry. What surprised: a feature merged to greengate's main while the release PR's checks ran, so the tag went on the PR head instead of the merge commit; and npm listed the version about two minutes after the publish job ended.

## Implementation review

- greengate (PR 683), implementation-review (opus): approve-with-changes; blocking: Phase 1 results unrecorded — fixed (63k, 28 s).
- relais, implementation-review (opus): approve-with-changes; 2 medium, 2 low, all fixed: the tagged commit tied to Phase 1's by a recorded diff, observations added, stale answer named, the 6.15.1 E404 recorded (61k, 41 s).
- deliberate: the Code review line's "three version strings" stays as the panel reviewed it (Decision log).

<!-- panel: repos=relais,greengate reviewers=backend,lang:rust,tui,unix,codex body-sha=82ee65c4e0d7 -->
