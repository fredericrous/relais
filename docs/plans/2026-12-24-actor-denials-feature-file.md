---
status: done
branch: prog/fleet-orchestrator/sylvan-wheel-actor-denials-feature-file
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/sylvan-wheel-actor-denials-feature-file
plan-id: p-01MAJWD7F7RN92Y1EQ2DTVBZ2H
---
# A feature file for actor denials

## Review panel

👉 **Decide:** none — approve if a parser with no consumer yet deserves its own feature.
📍 relais · 1 phase · next: none, the last phase. Panel: backend (sonnet).
**Changed by review:** the third Unknown condition, uncounted record shapes, and the inferred codec-error target are stated.
**Verdicts:** round 2 approve-with-changes, its one low applied in the feature file; words 377 → 420 (×1.11); remove 0, merge 0. ⚠ codex: usage limit.
📄 Full reviews: [2026-12-24-actor-denials-feature-file.reviews.md](2026-12-24-actor-denials-feature-file.reviews.md)

## Picture

```
 today                                  after
 -----                                  -----
 actor_denials.rs -> no feature         -> features/read-actor-denials.md
 cli/outcome.rs   -> 2 features         -> work-programme-tickets (file)
                                           watch-host-slots (:Sighup)
 greencrag check  -> 2 errors, exit 1   -> 0 errors, exit 0
```

One new feature file gives the parser an owner, and one split entry lets the
repository's mapping check pass.

## Goal

`crates/relais/src/actor_denials.rs` is owned by a feature, so a review of a
change to it has Rules to judge against, and `greencrag check` exits 0. The
map has no `## Goal anchor`.

## Non-goals

- No code change, and no consumer of the parser (good-moon).
- The three `after-malformed` warnings in `features/work-programme-tickets.md`
  stay: they do not fail the check, and an open branch (f218) edits those
  lines. They are reported as a leftover.

## Code review

- relais: none — markdown only

## Behaviour

No program behaviour changes. The feature map gains one feature and loses one
`code-overlap` error, reported once per file.

## Features

- `features/read-actor-denials.md` (new): Scenarios `gateway-log-read` and
  `gateway-log-unread`. Rules: what is read (one SAN, the run window), what is
  verified (a codec error's target is inferred from the latest tunnel and can be wrong), what is only suspected, that coverage is never complete, the three
  Unknown conditions (the third: no line of the actor in the run window, despite an allowed call), and that lines which are no actor's access record are counted (an unrecognised shape that names an actor is not). Its Notes say it has
  no consumer until the coordinator reads the gateway log.
- `features/watch-host-slots.md`: its `code` entry for `cli/outcome.rs`
  becomes `:Sighup`, the outcome the slots viewer added; the file stays
  with `work-programme-tickets`. No Rule or Scenario changes.

## Phases

- [x] Phase 1 — the feature file, the split entry and the ticket's closure:
  `features/read-actor-denials.md`, `features/watch-host-slots.md`,
  `docs/programmes/fleet-orchestrator/sylvan-wheel-actor-denials-feature-file.md`

## Verification

| Check | Expected | Observed |
| --- | --- | --- |
| `greencrag check` on the base | 2 errors, exit 1 | 2 errors (`outcome.rs`), 3 warnings, exit 1 |
| `greencrag check` on the branch | 0 errors, exit 0 | 0 errors, 3 warnings, exit 0 |
| `greencrag for crates/relais/src/actor_denials.rs` | `read-actor-denials` | `read-actor-denials` |
| each Rule read against `read`, `scan`, `parse_json` and `parse_egress` | each holds | each holds, after the wording fixes of the panel and of the implementation review |
| `relais programme check docs/programmes/fleet-orchestrator` | exit 0 | exit 0 |

## Decision log

- 2026-12-24 — a feature of its own, not a Rule of an existing one, because
  no existing feature reads an actor's log, and its two Triggers meet the
  rubric's floor. decided-by: agent (ADR-0080).

## Implementation review

- implementation-review (opus): approve; round 1 and one delta approve-with-changes, two lows on the codec-error Rule fixed; 99k + 28k + 20k tokens, 58 s + 18 s + 16 s. Drift: the two map files, unmapped.

## Outcome

`actor_denials.rs` has its feature file and `greencrag check` exits 0. The
three `after-malformed` warnings in `features/work-programme-tickets.md` stay.

<!-- panel: repos=relais reviewers=backend body-sha=b904b3fb85a9 -->
