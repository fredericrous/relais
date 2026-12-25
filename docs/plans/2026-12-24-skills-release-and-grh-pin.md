---
status: done
branch: prog/relais-modularise/windy-kelp-skills-release-and-grh-pin-bump
repos: [skills, grh, relais]
adrs: []
ticket: relais:relais-modularise/windy-kelp-skills-release-and-grh-pin-bump
plan-id: p-01MAKT8CX7FTN8CER8GNCFD53N
---
# Skills release and grh pin

## Review panel

👉 **Decide:** none — approve if both grh pins on skills move in one patch release.
📍 skills, grh, relais · 4 phases · 2 releases · all 4 phases shipped · next: the ticket's leftovers. Panel: backend, python, rust, tui, unix (sonnet); codex not launched: usage limit until 2026-12-26.
**Changed by review:** an upgrade check from 0.16.20; the five sums and a branch-build install checked before the merge; changelog wording.
**Verdicts:** round 1: 5 approve-with-changes; round 2: 5 approve; 0 carried; words 769 → 992 (×1.29, checks the findings asked for).
📄 Full reviews: [2026-12-24-skills-release-and-grh-pin.reviews.md](2026-12-24-skills-release-and-grh-pin.reviews.md)

## Picture

```
 skills main 136bd45 (holds #168)
   |
   +--tag v0.39.0--> greenharness-skills-0.39.0.tar.gz  (sweep, retro skill)
                     retro-weekly-0.39.0-<target>.tar.gz  (weekly retro)
                         |                 |
                    sha256 of each, from SHA256SUMS
                         v                 v
 grh catalog.toml:  skills_version    [part.tool.release] version
                    0.38.4 -> 0.39.0  0.37.0 -> 0.39.0
   |
   +--PR--> merge commit --tag v0.16.21--> GitHub, crates.io, Homebrew tap
```

grh holds two pins on the skills repository. Both move, or the sweep reads
both state directories and the weekly retro does not.

## Goal

A person who upgrades grh and runs `grh install workflow` gets the
worktree sweep and the `retro-weekly` tool that read both names, relais and
greenlift (skills #168), before this machine switches (ticket raw-fabric
waits for this).

## Non-goals

- No upgrade of the grh, the skills or the `retro-weekly` installed on this
  machine. raw-fabric's command list does not hold it either, so the ticket's
  report lists it as a leftover to file.
- No change to the code of skills, grh or their CI, and no bump of grh's other
  pins (greengate, greenbelay).

## Code review

- skills: none — a tag on main, no commit
- grh: none — version, checksum and changelog lines, no code
- relais: none — markdown only

## Behaviour

- `grh --version` prints `grh 0.16.21`.
- `grh install workflow` places the worktree-sweep skill of skills 0.39.0 and
  the `retro-weekly` of skills 0.39.0. A `retro-weekly` that grh adopted from
  PATH, or that changed since grh placed it, is kept as it is.

## Phases

- [x] Phase 1 — release skills: tag `v0.39.0` on `136bd45`, the head of skills'
  main, which holds #168 (`d293baf`) and whose two `check` jobs passed; push it
  with `greengate land --tag`. It ships
  `parts/workflow/skills/worktree-sweep/sweep.py` and
  `tools/retro-weekly/retro-weekly` as they are on main. No commit: skills has
  no version file and no changelog. If main has moved, tag its new head once
  its checks pass. Before tagging, compare the skill and agent names under
  `parts` at that commit with the part lists in grh's `catalog.toml`; a
  difference is a catalog edit that Phase 2 has to carry. A transient workflow
  failure is fixed by rerunning the failed jobs; a failure that needs a source
  change is fixed by v0.39.1. A pushed tag is never moved.
- [x] Phase 2 — grh 0.16.21, one PR merged on green: `catalog.toml` (both pins;
  the skills sum and the four `retro-weekly` sums are copied from the release's
  `SHA256SUMS`), `CHANGELOG.md`, `Cargo.toml`, `Cargo.lock`. The changelog
  section says what an upgrader gets: the sweep and `retro-weekly` read
  greenlift's names beside relais's; the sweep keeps a worktree when the board
  or relais cannot answer; `retro-weekly` stops a session after 20 minutes and
  reports failed sessions (`RETRO_SESSION_TIMEOUT`, in seconds, changes the
  limit for a `retro-weekly run` from a shell; the Monday job does not read
  your shell's variables); run `grh install greengate workflow` to place them
  (greengate holds tag-release, which now says which commit to tag); a
  `retro-weekly` that grh did not place (reported as `adopted`) is left as it
  is, so update or remove that copy first. A `macos-latest` job that GitHub
  never assigned to a runner does not block the merge.
- [x] Phase 3 — tag grh `v0.16.21` on that PR's merge commit, checked to be on
  main's first-parent line and with `greensummit/main-tests` at `success`, from
  a checkout at that commit, with `greengate land --tag`. Nothing is committed:
  the tag carries `CHANGELOG.md`. The same recovery as Phase 1, with 0.16.22 as
  the next version.
- [x] Phase 4 — close the ticket, one relais PR:
  `docs/programmes/relais-modularise/windy-kelp-skills-release-and-grh-pin-bump.md`
  with this plan (`docs/plans/2026-12-24-skills-release-and-grh-pin.md`).

## Verification

| Check | Expected | Actual |
|---|---|---|
| `git merge-base --is-ancestor d293baf v0.39.0` in skills | exit 0 | exit 0 |
| skills release workflow and assets | `success`; the skills tarball, four `retro-weekly` tarballs and `SHA256SUMS` | `success` (run 51568660078); the five tarballs and `SHA256SUMS` |
| downloaded skills assets | sums match `SHA256SUMS`; `sweep.py` and `retro-weekly` name `greenlift` | all five sums OK; both files name `greenlift` |
| `cargo test --locked --test catalog_tarball -- --ignored` in grh | passes on the bumped pin | 1 passed, before the merge |
| `cargo test` in grh | passes | 238 passed, before the merge |
| before the merge: the skills sum and each of the four `retro-weekly` sums in `catalog.toml`, by target, against the v0.39.0 `SHA256SUMS`; both versions | all five equal their own line; both pins at 0.39.0 | seven comparisons, all equal: two versions, five sums |
| before the merge: the PR branch's `cargo build --locked` binary, run as in the released-binary row below (scratch `HOME`, `RETRO_NO_LAUNCHCTL=1`), `grh install workflow --yes` | the placed `sweep.py` and `retro-weekly` equal the ones in the 0.39.0 tarballs (`cmp`) | exit 0; both files identical |
| grh release workflow and assets | `success`; five tarballs and `SHA256SUMS`; the host's tarball matches its sum | `success`, all nine jobs (run 51573506585); five tarballs and `SHA256SUMS`, all sums OK |
| grh crate 0.16.21 from crates.io | its `catalog.toml` holds both pins at 0.39.0 | both pins at 0.39.0, with the released sums |
| Homebrew tap formula | version 0.16.21 | 0.16.21, its four sums equal to `SHA256SUMS` |
| the released binary, `env -i HOME=<scratch> RETRO_NO_LAUNCHCTL=1 PATH=<jq's directory>:/usr/bin:/bin`, `grh install workflow --yes` | exit 0; the placed `sweep.py` and `retro-weekly` equal the ones in the 0.39.0 tarballs (`cmp`); this machine's retro launchd job (`launchctl print`) and plist are the same before and after | `grh 0.16.21`; exit 0; both files identical; the job and the plist unchanged |
| upgrade: in a second scratch HOME with the same environment, `grh install workflow --yes` with the released 0.16.20, then with the released 0.16.21 | the second run prints `retro-weekly: upgraded to 0.39.0`; the placed `sweep.py` and `retro-weekly` equal the ones in the 0.39.0 tarballs (`cmp`) | both exit 0; after 0.16.20 both files differed from 0.39.0; then `retro-weekly: upgraded to 0.39.0`, and both identical |

## Decision log

- 2026-12-24 — skills 0.39.0, a minor: the sweep and retro read a second name,
  a feature. decided-by: agent (ADR-0080).
- 2026-12-24 — the `retro-weekly` pin moves too, from 0.37.0: the ticket asks
  for the pin wherever grh holds it, and #168 changed that script.
  decided-by: agent (ADR-0080).
- 2026-12-24 — grh gets a release, 0.16.21, and not only a merged pin: the
  ticket wants a `grh` update to place the new sweep, and the catalog is
  compiled into the binary. A patch, as every catalog-only release.
  decided-by: agent (ADR-0080).
- 2026-12-24 — grh's generated `AGENTS.md` block was behind greengate 6.25.1,
  so its refresh rode the release PR, as the generated-block rule asks.
  decided-by: agent (ADR-0080).

## Outcome

skills 0.39.0 is released from `136bd45`. grh 0.16.21 pins it twice, for the
skills and for `retro-weekly`, and is published on GitHub, crates.io and the
Homebrew tap (grh [#102](https://github.com/greenharness/grh/pull/102), tag on
its merge commit `c9eb687`, where `greensummit/main-tests` was `success`). The
copies installed on this machine are still the old ones.
Before the skills tag, the skill and agent names at `136bd45` were the same as
at v0.38.4, so grh's part lists needed no edit.

## Implementation review

- grh, implementation-review (opus): approve-with-changes, one changelog line
  fixed, the `AGENTS.md` refresh deliberate; 57k tokens, 34 s. Delta: approve;
  24k, 15 s.
- relais, implementation-review (opus): approve-with-changes, two findings in
  the Resolution fixed; 83k, 56 s. Delta: approve; 26k, 20 s.

<!-- panel: repos=skills,grh,relais adds= reviewers=backend,language,tui,unix body-sha=f2aac1e38f03 -->
