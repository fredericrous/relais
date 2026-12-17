---
status: done
branch: prog/fleet-orchestrator/t52-tick-round-is-short
repos: [relais]
ticket: relais:fleet-orchestrator/t52-tick-round-is-short
plan-id: p-01MA1JMAB2JN85AP60NMYR69JZ
---
# A tick fetches each repository once

## Review panel

👉 **Decide:** none — approve if one fetch per repository per tick is the right first cut.
📍 relais · 1 PR · next: implement Steps 1 to 3. Panel: backend, rust, unix, tui, architect, po (sonnet).
**Changed by review:** the per-pass `DriveArgs` copy; GIT_TRACE count in Verification; profile step 0.
**Verdicts:** 6 approve-with-changes, backend delta approve; 2 low carried (baseline count on `main`, per-map read figure); words 322 → 497.

## Goal

A ready ticket starts within about two minutes whatever the number of maps.
Today `drive --all` runs one pass per map and each pass runs `git fetch
--prune origin` for its map's repository, so 66 maps over few repositories
fetch the same repository dozens of times (about 17 s a map, 20 minutes a
round). Fetch each repository once per tick, in parallel, before the passes,
and read every pass from that fetch.

## Steps

0. Profile one real round first (discovery, fetch, frontier and standings per
   map) with `time` and `GIT_TRACE`. The fetch change ships alone only if the
   fetch dominates; otherwise the Resolution names the other cost and the
   number reached.
1. In `targets` (`crates/relais/src/cli/programme/drive.rs`), in the branch
   where no slug is named (`--all`, the tick), when `fetch` is
   `Fetch::Origin`: take `load::repositories_with_programmes(root)`, sort and
   dedup, and fetch them once through `fetch_all` (private in
   `crates/relais/src/cli/programme.rs`, reached from the child module via
   `super::`; parallel, 8 at a time, each bounded by `FETCH_BACKSTOP`), before
   `eligible`, so the order of maps and the standings read fresh refs. A failed
   fetch is named on stderr by `fetch_all`, never changes the exit code, and
   its maps run on the last fetch.
2. In `drive_with`, hand every pass a copy `DriveArgs { fetch:
   pass_fetch(many, args.fetch), ..*args }` (`DriveArgs` becomes `Copy`; its
   fields are). `pass_fetch(many, requested)` is `LastFetch` when `many`, else
   `requested`: a named slug keeps its one fetch in its pass, `--no-fetch`
   stays `LastFetch`.
3. Tests: `pass_fetch` over its four inputs. The fetch itself is covered by the
   piloted `GIT_TRACE` count in Verification, since `fetch_all` shells out to
   git and has no seam.
4. The drive lock, the judgement caps, the capacity read, the spend ceiling,
   and the t42 reap and disk floor (once a round, outside the passes) are
   untouched: no pass logic changes. `--dry-run` fetches as before.
5. Resolution records the profile on this Mac: maps, round time and time to
   the first pass line before and after (fetch and per-map reads split), and
   what remains if the 2-minute target is not met.

## Non-goals

Parallel passes, reordering by ready tickets, a time box on a hung frontier
call (t51), and an unconditional fetch summary line: `fetch_all` prints its
line only on a terminal, and that contract stays.

## Verification

- `cargo test -p relais` passes the `pass_fetch` test.
- A piloted `relais programme tick --dry-run` on this Mac with `GIT_TRACE=1`
  on stderr: the count of `git fetch` processes equals the number of
  repositories with programmes (not the number of maps); the round time and
  the time to the first pass line are measured against the 20-minute
  baseline, target under 120 s.

## Code review

- relais: none — a small change in one crate, no new contract; the freshness of every tick read is checked by the piloted fetch count

## Verification results

- `cargo test -p relais pass_fetch_reads_the_last_fetch_unless_a_map_is_named`: 1 passed.
- `drive --all --dry-run` traced 90 s: 16 `git fetch`, one per repository (62 map directories); a named slug: 1. Round 13 min 22 s, target not met: per-map pass reads dominate (about 12 s a map, about 240 git calls). Recorded in the ticket Resolution; follow-up filed in the inbox.

## Implementation review

- implementation-review (opus): round 1 approve-with-changes, 5 findings (4 fixed, 1 deliberate: second directory scan is cheap); delta approve.

<!-- panel: repos=relais reviewers=backend,language,unix,tui,architect,po body-sha=3d2f359cc588 -->
