# Full reviews

- backend r1: approve-with-changes — self-close SIGHUP, killed follower never reaped, open/reap race, tab naming, numbers, observability. r2: approve-with-changes — missing record counts as live (applied); open retry, drain arithmetic, tab age (carried). Delta: approve-with-changes — use `setsid(2)` in `pre_exec`; define dead as session pid gone (both carried).
- lang:rust r1: rework — self-close, ownership, killed follower, race, `Cli` budget, resume line, test order. r2: approve-with-changes — `setsid(1)` absent on macOS (applied), tab age source, re-list before tab close, no-record-is-live, `close-pane` test (carried).
- tui r1: approve-with-changes — end line lost with pane, grace period, failure fallback, silent first reap, ownership test.
- unix r1: approve-with-changes — SIGHUP on self-close, killed follower, race with `open`, resume line, tick signal rule.

