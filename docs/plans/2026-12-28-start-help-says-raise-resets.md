---
status: done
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
             The new spend ceiling, in micro-USD (1000000 is 1 USD),
             for today only unless `--every-day` is given. ...
```

The option that raises the ceiling says what a raise does to the other nodes.

## Goal

A person who reads `greenlift orchestrator start --help` learns that raising the
ceiling on one node of a shared primary also resets the budget step of the others,
and that a node on its own state is unaffected by another node's raise.

## Non-goals

- What a raise does: `docs/plans/2026-12-27-raised-ceiling-resets-steps.md` built it.
- The rest of the help: the command's own text, `--every-day`, and the
  subcommand list of `orchestrator --help` stay word for word.
- `docs/SPEC.md` and `docs/shared-state.md`, which state the behaviour already.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

`--ceiling-micros`, which has no help text today, gets this one:

> The new spend ceiling, in micro-USD (1000000 is 1 USD), for today only
> unless `--every-day` is given. Where nodes share a primary, raising
> the ceiling resets every node's budget step: this node's at once, each
> other node's at its next tick, measured again against the new figure.
> A node on notional (subscription) spend resets only for a raise made
> without `--every-day`. A node on its own state is unaffected by
> another node's raise.

The text sits on the option, not in the command's description, because the
description is also the line `orchestrator --help` prints for `start`.
The notional sentence is there because on subscription spend only today's lift
counts as a raise (`tick_measured` in `crates/greenlift/src/cli/orchestrator.rs`), so the plain
sentence alone would be false for `--every-day`.

## Phases

- [x] Phase 1 — the help text, its test and the release note:
  `crates/greenlift/src/cli/orchestrator.rs`, `changes/start-help-raise-resets.md`

## Verification

- Run the built binary, `greenlift orchestrator start --help` → the text above
  under `--ceiling-micros`.
  → seven lines, none over 80 columns, word for word; `-h` prints the same.
- `diff` of `start --help` and of `orchestrator --help` between the base build and
  this one → only the `--ceiling-micros` entry differs (its layout included); the
  second diff is empty.
  → one hunk, the empty line under `--ceiling-micros` replaced by the text; the second is empty.
- A unit test renders the help of `start` through clap and asserts the whole
  `--ceiling-micros` text, the notional sentence included → passes; without the
  doc comment, or with any one sentence gone, it fails.
  → passes; with the subscription sentence removed it failed (run on the first wording).

## Rollback

Revert the pull request.

## Decision log

- 2026-12-28 — the text goes on `--ceiling-micros`, not in the command's description:
  nothing else in the help changes. decided-by: agent (ADR-0080)
- 2026-12-28 — the text says "this node's at once, each other node's at its next tick" (Codex, carried
  finding): `start` measures its own step again before it returns. decided-by: agent (ADR-0080)
- 2026-12-28 — `verbatim_doc_comment` on this option keeps the line breaks of the source, so an 80-column
  terminal wraps nothing (tui code review); `wrap_help` would lay out the rest of the help again.
  decided-by: agent (ADR-0080)

## Outcome

`--ceiling-micros` has its help text. Nothing else in the help changed.

## Implementation review

- implementation-review: approve on the confirming Delta; 5 fixed (the plan's quote and results, the release note, an assert that could not fail).
- backend: approve on the Delta; 1 low fixed. lang:rust: approve on the Delta; 1 low fixed. unix: approve.
- tui: approve on the confirming Delta; 4 low fixed (80 columns, what the ceiling caps, "for today only", the command's name).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=8a7fe34d8626 -->
