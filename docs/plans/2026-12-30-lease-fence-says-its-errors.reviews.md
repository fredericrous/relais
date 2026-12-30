# Full reviews: the lease fence says its errors

Round 1 (sonnet), all approve-with-changes:

- backend (37k, 61 s): "exit 0 forgets" is unreachable (removed); no key or time when
  the environment or the clock throws (fixed); no length bound (fixed).
- lang:typescript (37k, 73 s): no test would fail without the `register.ts` wiring
  (fixed); the same key and newline points (fixed); the mutation claim was too wide (fixed).
- tui (34k, 32 s): an older binary shows only the `--help` hint (rejected as a
  special case: unix's rule shows the usage error itself); key on the cause kind (fixed);
  flatten and cap (fixed).
- unix (31k, 33 s): the last stderr line often omits the cause (fixed); a throwing toast
  has its own line (fixed); sanitise and cap (fixed).

Round 2 (delta): lang:typescript and unix approve; backend and tui
approve-with-changes, every round-1 finding resolved. Carried into implementation:

- backend, low: the 160-character cut applies to the cause, not to the whole line.
- tui, medium: a cut cause keeps its first 60 and last 99 characters around `…`, since
  the reason sits at its end; the warning of the toast line is flattened the same way.

codex (high effort), approve-with-changes. Carried into implementation:

- medium: a test that a throttled line never suppresses a check: after two failures of
  one kind, exit 26 or 27 on the next call still denies, also when `log` throws.
