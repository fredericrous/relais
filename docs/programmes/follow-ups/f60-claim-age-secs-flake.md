+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The unreadable-claim test pins age_secs to 0

## Question

`programme::claim::tests::an_unreadable_claim_is_a_holder_of_its_own_kind` asserts `age_secs == 0`, and macOS CI saw 1 (run 46306516435, PR 665, a docs-only change; filed 2026-11-29). Should it pin the clock, or allow `0..=1`?

## Look at

- `crates/relais/src/programme/claim.rs` tests.

## Answer looks like

The test pins the clock, or accepts `0..=1` with the reason in a comment, and passes 50 runs in a row.
