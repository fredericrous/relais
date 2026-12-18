+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# relais scans a worker's test changes for a weakened test before review

## Question

Filed from [f94](https://github.com/fredericrous/decisions/blob/main/docs/programmes/follow-ups/f94-greenbelay-test-tampering-rule.md)'s final answer (decisions#762). greenbelay's marker rule was ruled out: over 28 days no agent weakened an existing test with a skip, focus or `continue-on-error`, so there was nothing for a deny or advise rule to catch. The one documented relais case has no marker: a test "quietly weakened to `assert!(!id.is_empty())`" (`coordinator/mod.rs:2918`). Would a review of a worker's test-file diff, before the reviewer runs, catch that case where no holdout covers the test file?

## Look at

- `coordinator/mod.rs` around line 2918 (the recorded case).
- The review step that a worker's patch passes before its verdict, and how a holdout is attached to a test file.
- decisions `docs/programmes/follow-ups/f94-greenbelay-test-tampering-rule.md`, the Resolution and its "Related, not this ticket" note.

## Answer looks like

A check that reads a worker's patch for an assertion that was loosened or a test that was removed or skipped, run before review and reported as a finding on the run, with a corpus case for the loosened `assert!` and for a legitimate edit that changes a test's expected value and must not fire; or a Resolution that says why the check stays out (for example, that the reviewer already sees the same diff).
