# Reviews of "Late hand-over writes nothing"

## Round 1

- backend: approve-with-changes, 63k, 101 s. (1) medium, a late claim can spoil the withdrawal: rejected as worded, `LeaseLost` on its release counts as done. (2) medium, give-back lines before the warning: accepted. (3) low, no test before the driver's release: accepted. (4) low, print the `Unanswered` text: accepted.
- lang:rust: approve-with-changes, 59k, 86 s. (1) high, no test reaches the row clear. (2) medium, the first check has no test. (3) medium, the warning cannot be asserted. (4) medium, the abandoned call's return value. (5) low, `LeaseLost` on the withdrawal's release. All accepted.
- tui: approve-with-changes, 54k, 60 s. (1) medium, "no row names it" with another holder: rejected, the session's own hold lives 30 min. (2) medium, a `next:` line: rejected, error and exit stay as today. (3) low, the first-line guarantee: accepted.
- unix: approve-with-changes, 58k, 58 s. (1) high, neither path prints. (2) low, the consequence before the cause. (3) medium, SIGINT under Non-goals. All accepted.

## Round 2

- tui, unix: approve.
- backend, lang:rust: approve-with-changes. The test of the first check must block ahead of that check: carried into implementation, with a hook on the driver's resume and the check between the resume and the release.

## Codex

- approve-with-changes. (1) medium, the fake's `release_ticket` checks its fence and clears the holder under two locks. (2) medium, a test must prove that its block point was reached, and bound its waits. Both carried into implementation.
