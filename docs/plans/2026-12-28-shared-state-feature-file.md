---
status: done
branch: prog/fleet-orchestrator/solar-turtle-shared-state-tick-rs-and-fake-rs-get-an-owning-f
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/solar-turtle-shared-state-tick-rs-and-fake-rs-get-an-owning-f
plan-id: p-01MAYCGBCAYFETRC5CA6N4YW9P
---
# Shared state feature file

## Review panel

👉 **Decide:** none — approve if one feature may own the whole `shared_state` directory except `switch.rs`.
📍 relais · 1 phase · 418 words · next: Phase 1. Panel: backend (sonnet), codex (final review).
**Changed by review:** an abandoned hand-over Rule; Outcomes qualified for a shared primary; the CLI test drawn and checked.
**Verdicts:** 2 rounds and codex, all approve-with-changes; 4 findings carried into the feature file (codex's high: give-backs are attempts); words 364 → 418 (×1.15).
📄 Full reviews: [2026-12-28-shared-state-feature-file.reviews.md](2026-12-28-shared-state-feature-file.reviews.md)

## Picture

```
 today                                    after
 -----                                    -----
 shared_state/tick.rs  -> no feature      -> share-state-between-nodes
 shared_state/fake.rs  -> no feature      -> share-state-between-nodes
 9 other files there   -> no feature      -> share-state-between-nodes
 tests/shared_state_cli.rs -> no feature  -> share-state-between-nodes
 shared_state/switch.rs                   -> work-programme-tickets (kept)
```

One new feature file owns every file under `shared_state` that has no owner.

## Goal

`tick.rs` and `fake.rs` under `crates/greenlift/src/shared_state/` have one
owning feature file that names them, and `greencrag for` reports no unmapped
file under `shared_state`. A review of a change there then has Rules to judge
against. The map has no `## Goal anchor`.

## Non-goals

- No code change.
- `switch.rs` stays with `work-programme-tickets`, which holds its Rules.
- The two `code-overlap` errors (`crates/greenlift-view/src/tui/`) and the
  five `after-malformed` warnings that `greencrag check` reports on the base
  stay: they concern other features.

## Code review

- relais: none — markdown only

## Behaviour

No program behaviour changes. The feature map gains one feature.

## Features

- `features/share-state-between-nodes.md` (new). Scenarios:
  `shared-state-selected`, `shared-ticket-start`, `shared-ticket-hand-over`,
  `shared-ticket-renewal`, `shared-client-checked`. Rules: the refusal without
  a client; what bars a start; which host takes a ticket; who wins a
  hand-over; an abandoned hand-over (it changes nothing more, and its withdrawal leaves no row naming the session and leaves another holder's ticket alone); renewal and release; the give-back after a refused local write;
  what the conformance suite runs on. Its Notes say what `fake.rs` is for. The hand-over and renewal Outcomes are stated for a shared primary; under `local` the launch proceeds with no lease or row.

## Phases

- [x] Phase 1 — the feature file and the ticket's closure:
  `features/share-state-between-nodes.md`,
  `docs/programmes/fleet-orchestrator/solar-turtle-shared-state-tick-rs-and-fake-rs-get-an-owning-f.md`

## Verification

| Check | Expected | Observed |
| --- | --- | --- |
| `greencrag for` over every tracked file in `src/shared_state/` and `tests/shared_state_cli.rs`, base | 12 unmapped, `switch.rs` mapped | 13 paths: 12 unmapped, `switch.rs` in `work-programme-tickets` |
| the same on the branch | 0 unmapped | 0 unmapped: 12 in `share-state-between-nodes`, `switch.rs` in `work-programme-tickets` |
| `greencrag check` on the branch | the base's 2 errors and 5 warnings, none new | the same 2 errors and 5 warnings, exit 1 on both |
| each Rule read against `tick.rs`, `mod.rs`, `node.rs`, `conformance.rs`, `tests/shared_state_cli.rs`, `cli/ctx.rs` and `docs/shared-state.md` | each holds | each holds, after the wording fixes of the reviews; with `external` and no client, `trust show`, `counter` and `programme holders` exit 3, and `doctor` lists a failing `shared_state` finding |
| `relais programme check docs/programmes/fleet-orchestrator` | exit 0 | exit 0 |

## Decision log

- 2026-12-28 — one feature for the directory, not one for `tick.rs` alone,
  because the ticket asks for no unmapped file under `shared_state` and the
  files serve one ability. decided-by: agent (ADR-0080).
- 2026-12-28 — files are listed one by one, because the directory glob would
  overlap `switch.rs`. decided-by: agent (ADR-0080).

## Implementation review

- implementation-review (opus): approve; round 1 approve-with-changes, its record gaps and overlap note fixed; 129k + 34k tokens, 64 s + 26 s. Drift: the new feature file, unmapped.

## Outcome

Every file under `shared_state` has an owning feature. The `code-overlap`
errors on `crates/greenlift-view/src/tui` stay, so `greencrag check` still
exits 1, as on the base.

<!-- panel: repos=relais adds= reviewers=backend body-sha=d8101391dcd1 -->
