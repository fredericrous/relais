---
status: active
branch: prog/follow-ups/f116-fold-writes-drift-line
repos: [relais]
adrs: []
ticket: relais:follow-ups/f116-fold-writes-drift-line
plan-id: p-01M9QEMJXD60BJ584V684XZTBX
---
# The fold writes a drift line

## Review panel

👉 **Decide:** none — approve if a `contradicts` drift line pages, holds the drive and is released by any map pause.
📍 relais · 3 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex: not run (programme ticket agent).
**Changed by review:** pause-skipped passes still read drift; a hold while no pause landed; event carries `at` and `until`.
**Verdicts:** round 1: 4 approve-with-changes; round 2: 4 approve; 7 carried into implementation; words 497 → 865 (×1.74, high findings).
📄 Full reviews: [2026-12-13-fold-writes-drift-line.reviews.md](2026-12-13-fold-writes-drift-line.reviews.md)

## Picture

```
 Done event -> fold run (brief + drift line if anchored)
   -> answer ends "drift: contradicts - x"
  next pass: read_drift -> drift_contradicts line -> notifier pages
  fold PR: decision ticket + map pause -> claim/launch exit 8
```

The fold answer's last line decides; the pause rides the fold's own PR.

## Goal

On a map with a `## Goal anchor`, the fold's model run judges the closed ticket against the anchor and ends its answer with `drift: serves|widens|contradicts — <line>`. A `contradicts` pauses the map for the person and pages the notifier (ticket f116, from f73 point 3).

## Non-goals

- The tripwire (charter ticket count) and the anchor backfills stay their own follow-ups.
- No new pause mechanism: the fold's PR writes the existing `pause` front matter, whose claim and launch exit 8 is already tested.
- A map with no `## Goal anchor` gets the brief it has today.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- `drive::brief` takes a `Said` struct (answer, plan-less preview key, `anchored`) instead of an 8th parameter. On an anchored map the `Done` arm adds the drift instruction: end with `drift: serves|widens|contradicts — <one line>` before the report line; `serves` folds as now; `widens` files a `grilling` ticket ("does <what widened> belong to G<n>?") that the widening follow-ups wait on through `blocked_by`; `contradicts` files a `mode = "hitl"` decision ticket and sets `pause = { reason = "drift: <line>", until = "<repo>:<slug>/<decision id>" }`, in one PR. The pause is written by the model: best effort, so the pass backs it (below).
- `drive::parse_drift` reads the last line starting `drift:` (case-insensitive, backticks trimmed); the verdict word is matched case-insensitively, then a `-`, `–`, `—` or `:`; an unknown verdict reads as none. The line has control characters stripped, whitespace collapsed and at most 200 characters, cut on a char boundary.
- A `read_drift` step reads each ended, cleanly finished `Done` run once (`Entry.drift_said`, default false; dry run reads nothing). It runs in a live pass and also in a pass skipped for a pause, since the fold's own merge pauses the map before the next pass. Order: append to `orchestrator/events.jsonl`, then set `drift_said` and write the store atomically; a failed append leaves it unset for the next pass, and a kill between can duplicate a line, which the page identity absorbs.
- `contradicts` appends `{"at","kind":"drift_contradicts","programme","ticket","line","until","event"}` (`until` the map's pause target, null when unpaused) and one stderr line. When the map is not paused, the pass starts no ticket, marks the entry `drift_hold` and says so; later passes hold while an entry has it, each printing one stderr line naming the ticket and the way out. Any `pause` on the map releases it: a pass that sees one clears the hold, so the person who judges the verdict wrong adds a pause and then removes it. `settle` keeps an entry with `drift_hold` past its 7 days. A dry run appends, writes and prints nothing.
- An anchored fold answer with no drift line appends `drift_missing` (not paged; the digest counts it).
- `notify::page_of` pages it, identity `drift_contradicts <programme>/<ticket> <day>`: `PAUSED <programme> - drift contradicts the goal anchor`, `<ticket>: <line>`, `decide: <until>`, or `HOLD, no pause landed` when `until` is null, `claude --resume <event>`. The digest lists it as `<programme>/<ticket> PAUSED: drift contradicts`, apart from held tickets.
- The skill's drive section names the drift line. Exit codes are unchanged: a paused map's claim and launch still exit 8.

## Phases

### Phase 1: brief and parser

- [ ] `crates/relais/src/programme/drive.rs`: `Said`, the drift brief, `parse_drift`, `Entry.drift_said` and `drift_hold`; brief and parser tests (non-final, `Drift:` case, unknown verdict, empty text, multi-byte dash, control characters, 10 kB line).

### Phase 2: the pass

- [ ] `crates/relais/src/cli/programme/drive.rs`: `read_drift` in live and pause-skipped passes, the hold, tests: an ended fold run answering `drift: contradicts — x` appends one event across two passes; unpaused, it starts nothing; a failed run is not read; a missing line appends `drift_missing`; a pause clears the hold; an old held entry survives `settle`; a dry run changes nothing.

### Phase 3: page, digest, skill

- [ ] `crates/relais/src/programme/notify.rs`: page, identity, stale `None`, digest line, `drift_missing` never paged, with tests.
- [ ] `claude-plugin/skills/programme/SKILL.md`: one paragraph.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| Brief | anchored / unanchored Done event | drift line named only when anchored | |
| Parser | `drift: serves - a`, `Drift: Widens — b`, `drift: contradicts: c`, `drift: maybe - d`, none, 10 kB, control characters | serves a, widens b, contradicts c, none, none, 200 chars, stripped | |
| Pass | ended fold run, `drift: contradicts — x`, two passes | one `drift_contradicts` line | |
| Hold | same, map unpaused | no ticket started; cleared once paused | |
| Missing | anchored fold answer, no drift line | one `drift_missing` | |
| Page | the event twice the same day | one page, decide line; digest line | |
| Lint | `cargo clippy -p relais --all-targets -- -D warnings` | clean | |

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=c4f6fb40f73a -->
