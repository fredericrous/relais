---
status: done
branch: prog/follow-ups/f117-pause-drive-past-charter
repos: [relais]
adrs: []
ticket: relais:follow-ups/f117-pause-drive-past-charter
plan-id: p-01M9QG1JTR7N795AP0R4X0WG9Q
---

# Pause a drive past its charter

## Review panel

👉 **Decide:** none — approve if a count over twice the approval charter should stop a drive.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex: not run (programme ticket agent).
**Changed by review:** backfill deferred (older binaries read the key as invalid); marker order and atomic write; exact idle line and parse message.
**Verdicts:** round 1: 4 approve-with-changes; round 2: lang:rust approve, 3 approve-with-changes (medium/low carried: repo-relative path, JSON `skipped`, skill ships with the binary, `disk_low` first); words 407 → 583 (×1.43, fixes of high findings).

## Picture

```
 approve -> charter_tickets = n
 drive pass: tickets > 2n ?
     -> scope_tripwire event, no launch
```

The approval records n; each drive pass compares the ticket count to 2n.

## Goal

Two programmes grew far past what was approved and no gate noticed (ticket f117). Approval records `charter_tickets = <n>` in the map's front matter. A drive pass on a map with more than `2 * charter_tickets` ticket files starts nothing and appends `scope_tripwire` to `orchestrator/events.jsonl`, until the person raises `charter_tickets` or pauses the map.

## Non-goals

- No change to `check`'s `serves` refusal (f73): the tripwire reads the ticket count only.
- A map without `charter_tickets` (standing maps, legacy maps) has no tripwire; the key is optional.
- No notifier text for the event beyond what `notify` already does with unknown kinds.

## Behaviour

- `parse_map_front_matter` in `crates/relais/src/programme/parse.rs` adds `charter_tickets` to its known-key list and accepts a positive integer that fits `u32`, else a problem on its line: `charter_tickets must be a positive integer, got "x" (e.g. charter_tickets = 4)`. It rides in `MapDoc.charter_tickets: Option<u32>` in `crates/relais/src/programme/model.rs`, without widening the 4-tuple return.
- Rollout: an older binary rejects the key as unknown and reads the map as invalid. So the key is not written to any map in this change; the one-off backfill of `docs/programmes/fleet-orchestrator/map.md` and `docs/programmes/relais-modularise/map.md` (ticket count at the approval commit) is filed as a follow-up for after the binary is installed.
- `pass` and `steps()` in `crates/relais/src/cli/programme/drive.rs`: when `loaded.tickets.len()` (all ticket files, closed ones included) exceeds `2 * charter_tickets` (computed in `u64`), the pass still reads launches, reaps closures, reads the frontier, runs events and settles, but skips `start_ready`, beside the `waiting == 0` test.
- Report: when nothing else ran, `idle: scope tripwire: <t> tickets > 2 x charter_tickets <n>; raise it or pause` (one line under 80 columns, exit 0, printed on every pass while the state holds); when events or closures also ran, the usual counts keep their line and `; scope tripwire` ends it.
- The event `{at, kind: "scope_tripwire", programme, tickets, charter_tickets}` goes through `relais::programme::orchestrator::append_json`. It is remembered by a marker file in the programme's drive dir, keyed on the `(tickets, charter_tickets)` pair: append first, then write the marker (temp file and rename); an unparsable marker counts as unseen, a crash between the two repeats one event; the marker is deleted on a pass where the tripwire is not active. A dry run writes neither.
- The programme skill's Chart step 5 `Approve` writes `charter_tickets = <ticket count>`.

## Phases

### Phase 1: key, tripwire, skill text

- [x] Key in `crates/relais/src/programme/parse.rs` and `crates/relais/src/programme/model.rs`.
- [x] Tripwire in `crates/relais/src/cli/programme/drive.rs`.
- [x] `claude-plugin/skills/programme/SKILL.md` Approve step and the front-matter paragraph.
- [x] Tests: parse unit tests; drive-pass tests in `crates/relais/tests/programme_drive.rs`.

## Verification

| Check    | Input                             | Expected                                                                     | Actual                                                                                                  |
| -------- | --------------------------------- | ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Parse    | `charter_tickets = 4`, `0`, `"x"` | 4 read; the others a problem                                                 | `charter_tickets_is_read_and_a_bad_value_is_a_problem_that_keeps_the_approval` ok (4, 0, "x", -1)       |
| Tripped  | 4 tickets, `charter_tickets = 1`  | no `launched`, exit 0, `scope_tripwire` once in events.jsonl over two passes | `a_map_past_twice_its_charter_starts_nothing_and_says_so_once` ok: no launch, one event over two passes |
| Boundary | 4 tickets, `charter_tickets = 2`  | launches as before                                                           | same test: `launched t1` at 4 == 2 x 2, no new event                                                    |
| Resume   | tripped map, key raised           | next pass launches; marker deleted                                           | same test: key raised launches; lowered again emits a second event                                      |
| No key   | map without `charter_tickets`     | launches, no event                                                           | `a_map_without_charter_tickets_has_no_tripwire` ok                                                      |

## Code review

- relais: backend, lang:rust

## Implementation review

- implementation-review (opus): approve-with-changes, Delta approve; fixed: flag arguments and `&mut` output parameter (`Tripwire` type, `note_tripwire(Option<&Tripwire>)`), idle line under 80 columns, dry-run test, failed write counted; deliberate: feature drift (a feature file line for the tripwire) left for later, advisory.
- backend (sonnet): approve-with-changes, Delta approve-with-changes (low); fixed: failures counted, wording once per distinct count, second parse removed; deliberate: the dry-run marker check reads `drive/` as the code does.
- lang:rust (sonnet): approve-with-changes, Delta approve-with-changes (low); fixed: typed tripwire, `FrontMatter` struct, clone, `format!`; deliberate: bare `io::Error` text, `map_err` push closure kept as the file's style.
- After merging origin/main (one conflict in `Pass::steps`, resolved as drift hold, then tripwire, then `start_ready`), the three reviewers re-read the merged tree: implementation-review approve, backend and lang:rust approve-with-changes (lows). Deliberate: the tripwire's stderr line on a dry run (the report line says it anyway); a persistent marker-write failure repeats the event each pass but counts in `failures`; a drifted-and-tripped map has no test; a feature-file rule for the tripwire is left for a later ticket.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=05e5ca9dcd41 -->
