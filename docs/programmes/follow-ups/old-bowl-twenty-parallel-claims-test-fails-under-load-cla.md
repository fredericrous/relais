+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# twenty parallel claims test fails under load: claim lock held 2 s

## Question

The test that runs twenty parallel claims (`twenty_parallel_claims_exit_zero_and_write_one_value`) fails under load. The claim lock stays held for 2 s, so the parallel claims time out and the test reports a failure.

This is a recurrence of [genial-kite](genial-kite-the-twenty-parallel-claims-test-is-flaky-under-l.md) (closed 2026-12-25). That ticket fixed the sync-per-claim hold and the 2 s count, now 20 s. Check first whether [#1378](https://github.com/fredericrous/relais/pull/1378) (merged 2026-12-24, the four flaky-test filings) already covers this path. If it does, close this ticket with the link; otherwise fix the hold that still reaches 2 s under load.

## Look at

- `genial-kite`'s Resolution for the cause already fixed.
- The claim lock in the claims code, and the test `twenty_parallel_claims_exit_zero_and_write_one_value`.
- Reproduce under load before and after the fix (the test run alone passes; run it with the load on).

## Answer looks like

Either a link to the existing fix, or a change that keeps the claim lock under 2 s under load, with the test passing under load.

## Done when

- The test passes under load on the repository's checks, and its Resolution says which path held the lock 2 s.
