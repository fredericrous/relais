---
status: done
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
- `notify::page_of` pages it, identity `drift_contradicts <programme>/<ticket> <day>`: `PAUSED <programme> - drift contradicts the goal anchor`, `<ticket>: <line>`, `decide: <until>`, or, when `until` is null, `HELD <programme> - drift contradicts the goal anchor, no pause seen` with the release steps, `claude --resume <event>`. The digest lists it in a `drift` section as `<programme>/<ticket> PAUSED: drift contradicts - <line>` (`HELD, no pause` when `until` is null), apart from held tickets.
- The skill's drive section names the drift line. Exit codes are unchanged: a paused map's claim and launch still exit 8.

## Phases

### Phase 1: brief and parser

- [x] `crates/relais/src/programme/drive.rs`: `Said`, the drift brief, `parse_drift`, `Entry.drift_said` and `drift_hold`; brief and parser tests (non-final, `Drift:` case, unknown verdict, empty text, multi-byte dash, control characters, 10 kB line).

### Phase 2: the pass

- [x] `crates/relais/src/cli/programme/drive.rs`: `read_drift` in live and pause-skipped passes, the hold, tests: an ended fold run answering `drift: contradicts — x` appends one event across two passes; unpaused, it starts nothing; a failed run is not read; a missing line appends `drift_missing`; a pause clears the hold; an old held entry survives `settle`; a dry run changes nothing.

### Phase 3: page, digest, skill

- [x] `crates/relais/src/programme/notify.rs`: page, identity, stale `None`, digest line, `drift_missing` never paged, with tests.
- [x] `claude-plugin/skills/programme/SKILL.md`: one paragraph.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| Brief | anchored / unanchored Done event | drift line named only when anchored | `a_fold_brief_names_the_drift_line_only_on_an_anchored_map` ok |
| Parser | `drift: serves - a`, `Drift: Widens — b`, `drift: contradicts: c`, `drift: maybe - d`, none, 10 kB, control characters | serves a, widens b, contradicts c, none, none, 200 chars, stripped | `parse_drift_reads_the_last_drift_line_whatever_its_case_and_dash` ok |
| Pass | ended fold run, `drift: contradicts — x`, two passes | one `drift_contradicts` line | `a_contradicts_answer_appends_one_event_holds_and_is_read_once`, `a_live_pass_reads_a_contradicts_answer_appends_it_and_starts_nothing`, `a_pass_skipped_for_a_pause_still_records_the_fold_answer_with_its_until` ok |
| Hold | same, map unpaused | no ticket started; cleared once paused | `a_contradicts_answer_appends_one_event_holds_and_is_read_once`, `a_dry_run_reads_no_drift_and_a_pass_without_a_hold_starts_the_ready_ticket`, `settle_keeps_a_held_fold_run_past_its_week` ok |
| Missing | anchored fold answer, no drift line | one `drift_missing` | `serves_and_widens_append_nothing_and_a_missing_line_is_recorded_on_an_anchored_map` ok |
| Page | the event, paused and not | identity `drift_contradicts p/t1 <day>` (the notifier's existing identity dedup gives one page a day), decide or release line; digest line | `a_drift_contradicts_line_pages_paused_with_its_decision_and_a_missing_one_never_pages` ok |
| Lint | `cargo clippy -p relais --all-targets -- -D warnings` | clean | clean |

## Decision log

- The read and its event writes live in a new `crates/relais/src/cli/programme/drift.rs` (behind a `Sink` trait for tests) rather than growing `cli/programme/drive.rs` past 2,900 lines.
- A fold run with no `DONE`/`HELD` line counts as failed (`run_failed`) and is retried, so its drift line is not read; only cleanly ended runs are.
- Implementation review: the page and digest say `HELD`, not `PAUSED`, when no pause is seen; the paused-pass read reports lock and store errors on stderr; `drift::read` branches on a `Finding` enum.
- Carried tui findings implemented: page line cut at 160 with `...`, digest `drift` line with the reason cut at 80, `unchecked` section, hold stderr line naming the release.

## Implementation review

- implementation-review (opus): approve-with-changes, Delta approve-with-changes, final Delta approve; fixed: paused-pass errors reported, dry-run and live tests, page row wording, plan text, undriven-map guard, feature Rule; 91k+61k+39k tokens.
- backend (sonnet): approve-with-changes, Delta approve; fixed: live-pass and paused-pass tests, swallowed errors, "no pause seen" wording; 43k+32k.
- lang:rust (sonnet): approve-with-changes, Delta approve; fixed: `Finding` enum, `ticket_of`, visibility; deliberate: `push_str(&format!)` kept, as in the rest of notify.rs; 41k+27k.
- unix (sonnet): approve-with-changes, Delta approve; deliberate: a paused pass's store-write failure stays on stderr (no report step), a held pass exits 0 (changelog says so); 42k+27k.
- tui (sonnet): approve-with-changes, Delta approve; fixed: `HELD` vs `PAUSED`, two-line held message, release steps on the page, `drift_missing` wording; 38k+27k.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=c4f6fb40f73a -->
