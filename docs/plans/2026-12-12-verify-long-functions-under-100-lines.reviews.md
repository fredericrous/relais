# Full reviews: verify long functions

- round 1 backend: approve-with-changes (verification weak, `ended_with` capture); applied.
- round 1 lang:rust: approve-with-changes (high: error-path tests, HumanSignOff guard); applied.
- round 1 unix: approve-with-changes (ordering invariants, drop(admitted)); applied.
- round 1 tui: approve, no findings.
- round 2 backend: all four resolved. Carried into implementation: test count rises by added tests; measure each function's line count; name test location.
- round 2 lang:rust: resolved. Carried: state the waiver marker; helpers never emit `CheckEnded`, only `run_attempt` does.
