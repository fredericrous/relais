# Reviews: relais ports build, PR 0 hygiene

Round 1: backend, lang:rust, unix, tui, all approve-with-changes; findings applied by plan-apply. Round 2: tui approve; backend, rust, unix approve-with-changes (low only), carried into implementation:

- The Goal sentence should also name `GIT_OPTIONAL_LOCKS=0` (the Behaviour line does).
- `is_ancestor` in `revert.rs` is read-only: reword "writes that take their own lock" to "write calls take their own lock, read calls do not need the refresh".
- The frame check compares stdout too, expected exit code 3.
- Verification adds `grep -c 'Stdio::null'` equal counts on the three routing files, main vs branch.
- `cargo tree -p greenlift-verify` still lists the ledger through `greenlift-routing`; the check is on the manifest and `cargo tree -p greenlift-verify --depth 1`.
