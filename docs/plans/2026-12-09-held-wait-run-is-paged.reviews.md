# Full reviews: A wait run that ends HELD reaches the phone

## Round 1 (sonnet)

- backend, approve-with-changes (20k, 20 s): DONE/no-report never emitted (high, accepted: DONE read once, no report the follow-up); alive/killed runs (accepted); failure-path rows (accepted, no store-write-failure integration row); digest and cost (accepted); picture (accepted).
- lang:rust, approve-with-changes (26k, 33 s): Entry.cwd field (high, rejected: cwd from the session's state record, session from the key); emitted doc (accepted); lock dropped before start_runs (accepted); test rows (accepted); digest arm (accepted).
- tui, approve-with-changes (17k, 15 s): resume command in page (high, accepted); HELD WAIT prefix; action verb `held wait`; reason cap via Report.text; fallback rows; digest wording (all accepted).
- unix, approve-with-changes (17k, 25 s): reason from Report.text (accepted); tick exit status unchanged on failed append (rejected: consistent with t21's give-up append, exit 1); rows (accepted); re-read loop named (accepted); kill window stated (accepted).

## Round 2 (sonnet)

- backend, approve-with-changes (23k, 8 s): all resolved; new low: seat tui in Code review (carried into implementation).
- lang:rust, approve (31k, 11 s): all resolved; low: shell_quote the cwd, colon-safe key parse (carried).
- tui, approve-with-changes (21k, 9 s): all resolved; low: action line drops `cd` without a cwd, empty reason reads `held` (carried).
- unix, approve-with-changes (21k, 11 s): new medium: `claude --resume` against a live waiting process (carried: the text says to resume once the process ends, as given_up_hint); low: POSIX quoting, a mismatched session_id row (carried).

## Codex (gpt, high effort)

- approve-with-changes: `at` must be the harvest time with `wait_at` the episode (high, accepted, applied); pin `wait_held` identities in the notifier state forever against a 48 h store-write failure (high, rejected: unbounded state for a double fault; one late duplicate page accepted).

## Codex delta (sonnet)

- backend, lang:rust, tui: resolved; unix: approve. Low notes carried: a key parse test with colons, the 24 h edge of the freshness filter.
