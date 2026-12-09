# Full reviews: Features cover the unattended drive

## backend (sonnet), round 1: approve-with-changes (19k tokens, 19 s)

1. [medium] The `model_floor` refusal was "a Rule of `check`", but no `check` feature exists. Accepted: it now sits under the `cli:relais programme check` Scenario.
2. [medium] Verification for the Rules was not observable. Accepted: it now compares the Rule numbers to the constants in `budget.rs` and `drive.rs`, and runs a bad `model_floor` through `check`.
3. [low] Phase 1 named no file. Accepted.
4. [low] The Picture implied relais holds the session-state label. Accepted.
5. [low] Phase 2 had no trigger. Accepted: it runs after the relais PR merges.

## backend (sonnet), round 2: approve (22k tokens, 8 s)

All 5 findings resolved; no new findings.

## codex

Not run: this is a Markdown-only change with no risk (ADR-0063).
