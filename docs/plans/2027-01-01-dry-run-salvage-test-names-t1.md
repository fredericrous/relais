---
status: done
branch: prog/fleet-orchestrator/tender-beam-the-dry-run-salvage-test-asserts-the-claim-of-t1
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/tender-beam-the-dry-run-salvage-test-asserts-the-claim-of-t1
---
# Dry-run salvage test names t1

## Goal

`a_dry_run_starts_a_salvaged_ticket_whose_ended_session_holds_it` ends with `assert!(!claims.is_empty())`, which any ticket's claim satisfies. Make it assert that the claims hold `t1`.

## Change

In `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`, replace that assertion with `claims.contains_key("t1")` (`Store::holds` returns a map by ticket id).

## Verification

- Input: `cargo test -p greenlift --bins a_dry_run_starts_a_salvaged_ticket`.
- Expected: one matching test runs and passes; it fails if the dry run drops t1's claim.
- Actual: `a_dry_run_starts_a_salvaged_ticket_whose_ended_session_holds_it ... ok`, `test result: ok. 1 passed; 0 failed; 834 filtered out`.

## Code review

Declared code review for relais: none — one test assertion.

## Implementation review

- implementation-review: approve-with-changes; the one finding (record the observed Verification result) fixed above; about 71k tokens, 48 s.
