# Full reviews: second signal guards reclaim and clone git

## Round 1 (sonnet)

- backend: approve-with-changes, 68k tokens, 58 s. 1 [blocking] `programme reap` runs on `Real` (cancel `None`), so it has no flag-cancelled `git` through `run_process`; drop reap (accepted). 2 [medium] guarding `run_process` also guards `stranded`'s board read and probes and the drive intake's `branch_tips`; say so (accepted). 3 [medium] one test per guard site (accepted).
- lang:rust: approve-with-changes, 61k, 95 s. 1 [blocking] reap as backend#1; 2 [high] one test per site; 3 [medium] the pty harness is private to `programme_drive.rs`; 4 [medium] RealProbes callers widen the scope. All rejected as duplicates of backend#1, backend#3, unix#3 and backend#2.
- tui: approve-with-changes, 43k, 56 s. 1 [high] wider scope (duplicate of backend#2); 2 [medium] state the pipe-drain limit in the Rules (accepted); 3 [low] `reunite`'s advice after a cancelled `git remote get-url` is wrong; leftover (accepted).
- unix: approve-with-changes, 58k, 89 s. 1 [high] wider scope (duplicate of backend#2); 2 [medium] assert exit 130 (rejected: a second Ctrl-C that misses the window lands after the guard drops and may end greenlift by the signal); 3 [medium] keep the 200 ms settle and share the harness (accepted).

## Round 2 (resumed seats)

- backend: approve-with-changes, 72k, 13 s. Round 1 resolved. 1 [low] the drain is about 10 s (stdout then stderr), not 5 s: carried into implementation.
- lang:rust: approve-with-changes, 71k, 22 s. Round 1 resolved. 1 [low] `reap`'s launches probe is flag-cancelled with no guard; narrow the Non-goal and list it as a leftover: carried into implementation.
- tui: approve, 52k, 11 s. Round 1 resolved.
- unix: approve-with-changes, 69k, 25 s. Round 1 resolved, rejection of #2 accepted. 1 [low] assert 130 whenever the status has a code: carried into implementation.

## Codex (high effort)

- approve-with-changes. 1 [medium] with stdin (`git_fed`) a third 5 s wait can follow the two drains: up to 15 s; document it and consider a focused regression: carried into implementation.
