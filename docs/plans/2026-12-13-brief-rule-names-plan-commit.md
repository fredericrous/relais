---
status: done
branch: prog/follow-ups/f122-brief-rule-names-plan-commit
repos: [relais]
adrs: []
ticket: relais:follow-ups/f122-brief-rule-names-plan-commit
plan-id: p-01M9R5643BY1GEY41JDHHJCKNQ
---
# A Rule says the brief names the plan commit

## Review panel

👉 **Decide:** none — approve if one Rule naming the brief's plan-commit sentence closes f122.
📍 relais · 1 phase · next: Phase 1. Panel: backend (sonnet).
**Changed by review:** verification names its checks; fragment question made a step.
**Verdicts:** round 1 approve-with-changes; round 2 approve-with-changes (2 low carried into implementation); words 274 → 319 (×1.16).

## Picture

```
 Rule (features file)
    |  states
    v
 brief() sentence <-- asserted by -- brief test
```

The new Rule states the sentence `brief()` renders, and the brief test asserts it.

## Goal

The launch brief tells a ticket session that a code or config ticket's first commit is the plan `docs/plans/<date>-<slug>.md` with the filled `ticket:` key, and that the push guards recognise the ticket only by it. No Rule in `features/work-programme-tickets.md` says so, so a later edit to `brief()` could drop the sentence unnoticed (ticket f122).

## Non-goals

- No change to `brief()` or its wording.
- No other Rule on the ticket protocol.

## Behaviour

- `features/work-programme-tickets.md` gains one Rule: the launch brief names the plan commit of a code or config ticket, `docs/plans/<date>-<slug>.md`, with the ticket's filled `ticket: <repo>:<slug>/<id>` key in its front matter, and says the push guards recognise the ticket only by it. Wording follows the sentence `brief()` renders.
- The brief test `the_brief_names_the_ticket_both_sessions_and_the_last_line` in `crates/relais/src/programme/launch.rs` already asserts that exact sentence with a filled key, and that no `<repo>:` placeholder is left; it is the Rule's check, and the Rule names it.

## Phases

### Phase 1: the Rule

- [x] Add the Rule after the launched-session Rules in `features/work-programme-tickets.md`.
- [x] Check `changes/` and the repository's changelog rule; add a fragment if it asks for one for a `features/` edit.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| Brief test | `cargo test -p relais the_brief_names_the_ticket` | passes | 1 test ok (`greenbelay quiet`, rc 0) |
| Rule matches brief | grep the Rule and `launch.rs:156-157` for `docs/plans/<date>-<slug>.md`, `push guards`; the Rule's `ticket: <repo>:<slug>/<id>` against `ticket: {ticket}` in `brief()` (the test asserts the filled `ticket: alpha:p/t2`) | each phrase in both | Rule at `features/work-programme-tickets.md:157` matches `launch.rs:156-157` |
| Feature check | commit gate (`greengate`), `relais programme check docs/programmes/follow-ups` | exit 0 | 25 checks passed; check rc 0 |

## Code review

- relais: none — one documentation Rule, no code change

## Implementation review

- implementation-review (opus): approve-with-changes; fixed: phase ticked, Actual column added, `{ticket}` placeholder wording in the check. Deliberate: no fragment (internal feature Rule); `features/` unmapped drift is pre-existing, not this change.

<!-- panel: repos=relais adds= reviewers=backend body-sha=64accd59cd96 -->
