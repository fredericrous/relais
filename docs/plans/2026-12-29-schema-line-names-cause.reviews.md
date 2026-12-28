# Full reviews

Round 1 (sonnet): backend approve-with-changes (54k, 56 s): high, non-server errors hid the cause;
medium, `reconnect failed:`; medium, Picture; low, exact assertion. All applied. lang:rust
approve-with-changes (41k, 38 s): high, same as backend, applied that way; low, prune and expire call
`cause`, rejected (they keep every source). tui approve-with-changes (37k, 31 s): high, same; low, a
source can quote a password, met by the io-only rule. unix approve-with-changes (34k, 26 s): high, same.

Round 2: tui approve (32k), unix approve (27k). backend approve-with-changes (42k): low, verification
row 3 also needs `SERVICE_ACCOUNT` and `SA_DIR=crates/primary/tests/data`, carried. lang:rust
approve-with-changes (27k): medium, the port-1 reconnect assertion in `tests/health.rs` requires
`reconnect failed: error connecting to server: `, carried; medium, a unit test that `cause` of a
config parse error prints no source, carried.

Codex (high effort): approve-with-changes: medium, each start-up test asserts exit 2 with
`exit_code`, then `wait_for_line`, before reading `lines()` (the reader thread lags), carried.

