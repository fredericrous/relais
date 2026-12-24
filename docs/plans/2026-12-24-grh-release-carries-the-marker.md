---
status: done
branch: prog/relais-modularise/hasty-alder-grh-releases-the-catalog-marker
repos: [grh, relais]
adrs: []
ticket: relais:relais-modularise/hasty-alder-grh-releases-the-catalog-marker
plan-id: p-01MAJX5EVMVAXCGW0EBPKNX34Z
---
# grh release carries the marker

## Review panel

👉 **Decide:** none — approve if a catalog-only patch release is enough for the machine switch.
📍 grh, relais · 3 phases · 1 release · next: Phase 1. Panel: backend, rust, tui, unix (sonnet); ⚠ codex: usage limit until 2026-12-26.
**Changed by review:** recovery after a partial publication; changelog content; an isolated install/uninstall check of the released binary.
**Verdicts:** round 1: 1 approve, 3 approve-with-changes; final backend: approve; 0 carried; words 458 → 627 (×1.37, all fixes of wrong or unverifiable statements).
📄 Full reviews: [2026-12-24-grh-release-carries-the-marker.reviews.md](2026-12-24-grh-release-carries-the-marker.reviews.md)

## Picture

```
 grh main 1776187 (#100)
   |
   v
 bump 0.16.20 --PR--> merge commit --tag v0.16.20--> Release workflow
                                                          |
                              guard -> build -> publish
                                                          |
                        +---------------------------------+
                        v                                 v
                  GitHub release                    crates.io crate
               (binary: greenlift:begin)     (catalog.toml: greenlift:begin)
                        |
                        v
                  Homebrew tap (formula points at the release tarballs)
```

The marker is on grh's main but in no release; after this plan every
published copy of grh 0.16.20 carries it.

## Goal

A person who installs or upgrades grh gets the `greenlift:begin` marker that
grh #100 added to `foreign_markers`. grh then leaves the files greenlift
places alone, as it does for relais, before this machine switches
(ticket raw-fabric waits for this).

## Non-goals

- The skills pin in `catalog.toml` stays at 0.38.4: ticket windy-kelp bumps it.
- No upgrade of the grh installed on this machine: ticket raw-fabric.
- No change to grh's code or its CI.

## Code review

- grh: none — a version bump and a changelog section, no code
- relais: none — markdown only

## Behaviour

- `grh --version` prints `grh 0.16.20`.
- With 0.16.20, `grh install` does not overwrite, and `grh uninstall` does not
  remove, a skill or agent file that holds `greenlift:begin` or `relais:begin`.
  Each names the mark in its output.

## Phases

- [x] Phase 1 — bump grh to 0.16.20 with its changelog section, one PR merged
  on green: `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`. The section says:
  `grh install` and `grh uninstall` now leave alone a skill or agent file that
  holds a `greenlift:begin` line, as they do for `relais:begin`; they report it
  as `carries the mark greenlift:begin, so it belongs to another tool`;
  `--replace` does not override this; nothing to run after upgrading.
  A `macos-latest` job
  that GitHub never assigned to a runner does not block the merge.
- [x] Phase 2 — tag `v0.16.20` on that PR's merge commit, checked to be on
  main's first-parent line, with `greengate land --tag`; then check what was
  published (Verification). Nothing is committed: the tag carries
  `CHANGELOG.md`. A transient failure, before or after the GitHub release
  exists (a `macos-latest` job never assigned, a `publish-tap` or
  `publish-crates` error), is fixed by rerunning the failed or cancelled jobs.
  A failure that needs a change to the tagged source is fixed by 0.16.21. A
  pushed tag is never moved.
- [x] Phase 3 — close the ticket, one relais PR:
  `docs/programmes/relais-modularise/hasty-alder-grh-releases-the-catalog-marker.md`,
  with this plan (`docs/plans/2026-12-24-grh-release-carries-the-marker.md`):
  phases ticked, Actual filled, status closed.

## Verification

| Check | Expected | Actual |
|---|---|---|
| `cargo test --lib skills` in grh at the tag | `a_greenlift_file_is_never_written_or_removed`, `a_relais_file_is_never_written_or_removed` and `the_shipped_catalog_keeps_both_names_marked` run and pass | 12 passed at the tag, the three among them |
| `git merge-base --is-ancestor 1776187 v0.16.20` | exit 0 | exit 0 |
| `git ls-remote origin 'refs/tags/v0.16.20*'` against the merge commit | the peeled `^{}` sha (the plain ref if there is none) is the merge commit | lightweight tag, `972967b`, the merge commit of grh #101 |
| Release workflow | conclusion `success` | `success`, all nine jobs (run 51501988977) |
| GitHub release | five tarballs and `SHA256SUMS`; the host's tarball matches its sum | five tarballs and `SHA256SUMS`; `x86_64-apple-darwin` matches |
| binary from that tarball | prints 0.16.20; every run is `env -i HOME=<scratch> PATH=/usr/bin:/bin`; after a clean `grh install`, a `greenlift:begin` line is added to a skill file it placed; `grh install --replace`, then `grh uninstall`, each name the mark and leave that file unchanged (`cmp` with a copy) | `grh 0.16.20`; both commands named the mark and `cmp` passed after each; an edited file without the mark was backed up and overwritten |
| crate 0.16.20 from crates.io | its `catalog.toml` lists both markers | `foreign_markers = ["relais:begin", "greenlift:begin"]` |
| Homebrew tap formula | version 0.16.20 | 0.16.20, its four sums equal to `SHA256SUMS` |

## Decision log

- 2026-12-24 — a patch version, 0.16.20: every grh release since 0.16.0 that
  changed only the catalog was a patch. decided-by: agent (ADR-0080).
- 2026-12-24 — released without waiting for windy-kelp's skills pin: the two
  tickets are independent, and that bump is its own release.
  decided-by: agent (ADR-0080).
- 2026-12-24 — the binary check installs the `greengate` part, not `workflow`.
  A first run with `workflow` loaded its `retro-weekly` launchd job into the
  real login session, since launchd does not follow `HOME`. The job was
  unloaded and the machine's own plist loaded again; it had not run.

## Outcome

grh 0.16.20 is published on GitHub, crates.io and the Homebrew tap, each
checked. The first tag push was refused before anything left: the lockfile
audit wants the checkout at the tagged commit. `greensummit/main-tests` was
`success` on `972967b` before the tag; main's `ci` run there ended `failure`
after it, only because `e2e (macos-latest)` was never acquired by a runner.

## Implementation review

- grh, implementation-review (opus): approve, no findings; 36k tokens, 26 s.
- relais, implementation-review (opus): approve-with-changes, two wording
  findings fixed; 82k, 32 s. Delta: approve; 17k, 8 s.

<!-- panel: repos=grh,relais adds= reviewers=backend,language,tui,unix body-sha=0120be57f039 -->
