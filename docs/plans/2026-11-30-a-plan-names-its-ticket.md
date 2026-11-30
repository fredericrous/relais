---
canonical: decisions:docs/plans/2026-11-30-a-plan-names-its-ticket.md
phases: [3]
status: done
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

## Decision log

- 2026-11-30 — The board's holds are applied in `cli/programme.rs` (`set_plan_held_aside`, ready and `branch_held`), not in `claim.rs` `next_in`/`next_anywhere`, which are unchanged: same behaviour, the board question stays out of the pure claim logic.
- 2026-11-30 — A plan holder never expires on its own; `--steal` takes it over, as the canonical plan accepts.

## Verification

Observed 2026-11-30: `cargo test -p relais --test programme_claims` 36 passed (new cases: a person-owned held ticket still occupies its programme, holder exit 3, `[]`, own worktree, own claim never asks, `--steal`, plan-id exemption, `next --claim` skip and occupied programme, absent/exit/deadline/no-`tickets` "could not ask", no orphan); `cargo test -p relais --lib install::` 87 passed; clippy clean. Not yet done: the real-machine scratch-worktree claim.

## Implementation review

- implementation-review: approve-with-changes, then Delta (a test for a held non-afk ticket added after it); fixed `let _` reason on its line, `value`/`result` names; deliberate: other candidates fine; `next` holds live in the cli.
- backend: approve-with-changes; fixed ticket id without repos skips the question; deliberate: no expiry for a plan holder, cwd read failure goes on.
- lang:rust: approve-with-changes; fixed an entry without a path is never own (test added); deliberate: error-type polish.
- unix: approve-with-changes; deliberate: Ctrl-C during the board question leaves it up to 20 s (read-only), no tty notice.
- architect: approve-with-changes; deliberate: adapter split and env read at the entry points left for a later change.
- Delta: implementation-review, backend, lang:rust, unix, architect approved the fixes (round-1 findings fixed or deliberate above).
