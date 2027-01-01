# Reviews of lock-sweep-cases-tested

## Full reviews (reference)

- backend (round 1, 55k, 184 s): approve-with-changes. Fixture isolation, T4 ending, tests listed as run. Applied.
- lang:rust (round 1, 49k, 79 s): approve-with-changes. Non-lock files kept (high), T7. Applied.
- tui (round 1, 44k, 37 s): approve-with-changes. T6 asserts cause. Applied. Round 2 (21k, 14 s): approve.
- unix (round 1, 46k, 55 s): approve-with-changes. Platform gating, git isolation, T6 stub. Applied.
- round 2: backend (41k, 51 s) high: fetch_board inherits GIT_DIR. Applied. lang:rust, unix: same point.
- backend re-run (49k, 45 s): approve-with-changes. Carried: date the GIT_DIR-run lock ahead; draw T7.
- codex (high effort): approve-with-changes. Carried: T8, a directory symlink is not followed; T1/T2 assert count and no failures.
