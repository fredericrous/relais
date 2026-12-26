---
status: done
branch: prog/fleet-orchestrator/starry-garden-drive-round-reads-have-a-deadline
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/starry-garden-drive-round-reads-have-a-deadline
plan-id: p-01MASXY53KQXGKT0W04N1WRMM2
---
# Round order reads have a deadline

## Review panel

👉 **Decide:** none — approve if a third of the wall per repository is enough for a healthy one (decided-by: agent (ADR-0080)).
📍 relais · 1 PR · next: Phase 1. Panel: backend, architect, lang:rust, po, tui, unix (sonnet-5-6), codex.
**Changed by review:** a per-repository share instead of one shared budget; cuts judged by `was_cut()`; the bound claimed is git busy time.
**Verdicts:** round 1 6 approve-with-changes, backend approve on the final body, codex rework (2 applied as wording); 3 carried; words 443 → 700 (×1.58, correctness additions).
📄 Full reviews: [reviews](2026-12-26-round-order-reads-have-a-deadline.reviews.md)

## Picture

```
 drive --all
   fetch (unchanged)
   eligible  [round wall 300 s; each repository at most a third of it]
     repo A: list, map p                    -> read, will run
             map q   --cut--x               rest of A dropped, said
     repo B: list, maps                     -> read, will run
     ...     round wall spent               -> not read, counted
   passes of the maps read (each with its own 300 s, unchanged)
```

A slow repository is cut at its share; later ones are read while time remains.

## Goal

The git reads that order a drive round (`eligible`: each repository's listing,
each map's load, holds and standings) have no limit on their sum, so one slow
repository holds the whole round before any map is driven. They get a deadline;
past it the round runs the maps it read and says what it cut.

## Non-goals

- The round's `git fetch` (`fetch_all`), the cloner and the `gh` release reads
  keep their own walls.
- A pass's own reads (t68) and `GIT_TIMEOUT` are unchanged.
- A drive of one named map does not order anything.

## Behaviour

- The round's wall is `reads::wall_or_default()`: the same 300 s and the same
  `GREENLIFT_DRIVE_READS_WALL_SECS` as a pass, one variable, not a second one
  (decided-by: agent (ADR-0080)). A drive reads it once and hands it to the
  ordering and to the passes, so a bad value is warned about once.
- Repositories are read one at a time, each listed and then its maps read,
  through its own `gate.budgeted`: the smaller of a third of the wall and what
  is left of the round's wall. A gate counts git busy time, as a pass's does;
  the round's clock is elapsed time, read when a repository starts, without its
  `gh` release refreshes. So this bounds the git reads, not the instant the
  ordering returns: non-git work between calls is not cut. A slow repository is
  cut at its share and those after it are read while round time remains; three
  such can still exclude later ones in path order, and fairness across rounds is
  not attempted (decided-by: agent (ADR-0080)).
- A cut is judged by `gate.was_cut()`, not by an `Err`: `programmes_of`,
  `awaited_by` and `map_order` swallow it. It is checked after the listing, the
  load, and the holds and standings, before that step's output (row, notes,
  awaited repository, `standings unread` line) is used or said. The rest of
  that repository is dropped and the next one is read (skip, not fail the
  round).
- What was cut is one problem line per cut repository, formatted in
  `drive/reads.rs`, so the drive exits 1 as for any unreadable map:

  ```
  greenlift: cannot drive alpha/q: timed out after 100 s of git reads ordering the round; not read: the rest of alpha; set GREENLIFT_DRIVE_READS_WALL_SECS to raise the wall; time it by hand: time env GREENLIFT_DRIVE_READS_WALL_SECS=3600 greenlift programme drive --all --dry-run
  ```

  A cut listing names the repository instead of `<repo>/<slug>`. Repositories
  never started because the round's wall was spent are one more line with
  their count. With `--root`, the by-hand command carries it, shell-quoted.
- `Eligible` gains a `cut` field with those lines. `driving()` (the doctor's
  question) answers `Unknown` with the line, not `No`, when a cut left no map
  and no removed repository's map makes it `Yes`.

## Phases

1. **Phase 1, one PR:** bound the ordering reads in `crates/greenlift/src/cli/programme/drive/eligible.rs`, `crates/greenlift/src/cli/programme/drive/reads.rs` and `crates/greenlift/src/cli/programme/drive/tick.rs` (the `driving()` arm, the one wall lookup); tests in `crates/greenlift/tests/programme_drive.rs`; a fragment `changes/round-order-reads-deadline.md`; the variable's text in `crates/greenlift/src/cli/mod.rs` and `claude-plugin/skills/programme/SKILL.md`.

## Verification

- A test with a fake git that hangs one map's ordering standings read (the
  swallowed path) outside any pass: one `timed out after` line naming that map,
  no `standings unread`, the map read before it launches its ticket, the cut
  map launches none, exit 1.
- A test with two repositories where the first in path order hangs its listing:
  the second repository's map still launches its ticket.
- A test that `driving()` answers `Unknown` when the cut left no map (or, if
  the harness cannot reach it, a unit test of its arm).
- The repository's checks pass; a `drive --all --dry-run` on this host still
  lists its maps.

## Code review

- relais: backend, lang:rust

<!-- panel: repos=relais reviewers=architect,backend,lang:rust,po,tui,unix body-sha=f6724344bb13 -->

## Verification results

- Fake git hanging one map's standings read: one `timed out after` line naming `alpha/q`, `alpha/p` launched, exit 1. Passed.
- First repository's listing hung: `beta/q` launched. Passed.
- `driving()` answers `Unknown` on a cut with no map: unit test of its arm. Passed.
- Wall spent: the never-read repository is counted. Passed.
- `cargo test -p greenlift --test programme_drive` and `--lib --bins`: passed before the review fixes; after them, `clippy -p greenlift --all-targets` and the three new ordering tests passed (the first two 5 of 5 runs at load 30).
- Host, debug build of the rebased branch, `timeout 560 greenlift programme drive --all --dry-run` from the live checkout: 214 lines, first at 56 s, maps listed through the last one, no `timed out after` line.

## Implementation review

- Round 1: implementation-review (opus), backend, lang:rust (sonnet) approve-with-changes; holds-until, `0 s`, rename, match arm, spent-wall test fixed; 106k/90k/64k tokens, 78/125/51 s.
- Delta: backend, lang:rust approve; implementation-review approve-with-changes, dry run now recorded above; 59k/29k/27k tokens, 43/21/11 s.
- deliberate: refresh-time exclusion and the load/holds cut checks untested (same `cut()` pattern); the line names the budget that cut.

