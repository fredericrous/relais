---
status: active
branch: prog/fleet-orchestrator/fabled-anvil-orchestrator-start-help-says-a-raise-resets-the
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/fabled-anvil-orchestrator-start-help-says-a-raise-resets-the
plan-id: p-01MAY4J3M2J682Y6FR7KQNZBXF
---
# Start help says raise resets

## Review panel

👉 **Decide:** none — approve if the option, not the command's description, may carry the text.
📍 relais · 1 phase · 1 release · 396 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 4 approve-with-changes, then 3 approve and 1 approve-with-changes; codex approve-with-changes; 2 low carried; words 375 → 396 (×1.06).
**Changed by review:** the value and its unit; "by another node's raise"; the test asserts the whole text.
📄 Full reviews: [reviews](2026-12-28-start-help-says-raise-resets.reviews.md)

## Picture

```
before   --ceiling-micros <CEILING_MICROS>   (no text)

after    --ceiling-micros <CEILING_MICROS>
             The new ceiling, in micro-USD. Where nodes share ...
             (one line; the terminal wraps it)
```

The option that raises the ceiling says what a raise does to the other nodes.

## Goal

A person who reads `greenlift orchestrator start --help` learns that raising the
ceiling on one node of a shared primary also resets the budget step of the others,
and that a node on its own state is unaffected.

## Non-goals

- What a raise does: `docs/plans/2026-12-27-raised-ceiling-resets-steps.md` built it.
- The rest of the help: the command's own text, `--every-day`, and the
  subcommand list of `orchestrator --help` stay word for word.
- `docs/SPEC.md` and `docs/shared-state.md`, which state the behaviour already.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

`--ceiling-micros`, which has no help text today, gets this one:

> The new ceiling, in micro-USD. Where nodes share a primary, raising the ceiling
> resets every node's budget step at its next tick: the step is measured again
> against the new figure. A node on notional (subscription) spend resets only for
> a raise made without `--every-day`. A node on its own state is unaffected by
> another node's raise

The text sits on the option, not in the command's description, because the
description is also the line `orchestrator --help` prints for `start`.
The notional sentence is there because on subscription spend only today's lift
counts as a raise (`tick_measured` in `crates/greenlift/src/cli/orchestrator.rs`), so the plain
sentence alone would be false for `--every-day`.

## Phases

- [ ] Phase 1 — the help text, its test and the release note:
  `crates/greenlift/src/cli/orchestrator.rs`, `changes/start-help-raise-resets.md`

## Verification

- Run the built binary, `greenlift orchestrator start --help` → the text above
  under `--ceiling-micros`.
- `diff` of `start --help` and of `orchestrator --help` between the base build and
  this one → only the `--ceiling-micros` entry differs (its layout included); the
  second diff is empty.
- A unit test renders the help of `start` through clap and asserts the whole
  `--ceiling-micros` text, the notional sentence included → passes; without the
  doc comment, or with any one sentence gone, it fails.

## Rollback

Revert the pull request.

## Decision log

- 2026-12-28 — the text goes on `--ceiling-micros`, not in the command's description:
  nothing else in the help changes. decided-by: agent (ADR-0080)

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=8a7fe34d8626 -->
