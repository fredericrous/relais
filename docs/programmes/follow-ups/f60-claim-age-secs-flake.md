+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the unreadable-claim test pins the broken claim's mtime to `claim_now - 7` and asserts age 7; 50 runs in a row pass.

An unparsable claim's age is `now - mtime`; the test wrote the file, then read
`now_unix()`, so a second boundary between the two gave 1 (macOS CI, run
46306516435). The test now sets the file's mtime with
`std::fs::File::set_modified` and asserts `age_secs: 7`, which also shows the
age comes from the mtime. No production change. Verified: 50 runs in a row
pass; with `set_modified` removed the test fails (`age_secs` 0, not 7).
Plan: `docs/plans/2026-12-10-claim-age-secs-flake.md`.
