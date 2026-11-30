---
canonical: decisions:docs/plans/2026-11-30-a-plan-names-its-ticket.md
phases: [3]
status: active
---
Part of [A plan names its ticket, and claim sees it](https://github.com/fredericrous/decisions/blob/main/docs/plans/2026-11-30-a-plan-names-its-ticket.md).
This repository carries Phase 3: `relais programme claim` and `next --claim`
ask `greenbelay board --ticket` and refuse a ticket a plan on a non-`prog/`
branch holds.

Carried items for this phase: 2 (process-group kill dependency), 3 (re-check
the claim under the lock after the board call), 5 (a plan with no `plan-id`
is never exempt; tested and logged), 6 (`RELAIS_BOARD_TIMEOUT` in seconds; a
bad value warns and uses the default), 8 (one SKILL.md line on up to 20 s of
silence).

## Code review

- relais: backend, lang:rust, unix, architect (tui left out: stderr lines only, with no screen or interaction)
