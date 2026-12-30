# Reviews: a claim refusal names relais state that was not migrated

Round 1 (sonnet), four `approve-with-changes`, every finding accepted:

- backend (64k, 94 s): the launched-session test must fail with the exception
  removed; assert whole stderr in the unchanged cases; "not migrated" is false
  when a relais directory came back.
- lang:rust (56k, 59 s): test with a greenlift directory present, as in the
  incident, and absent; keep the `rearm` line; assert whole stderr.
- tui (47k, 53 s): the same wording finding; add a retry line.
- unix (49k, 34 s): no lines under `GREENLIFT_STATE_DIR`, which `migrate` refuses.

Round 2: backend (42k, 31 s), tui (14k, 10 s) and unix (38k, 36 s) `approve`.
lang:rust (29k, 28 s) `approve-with-changes`, one low, carried into
implementation: assert the refusal leaves no greenlift directory behind.

Codex (high), `approve-with-changes`, one medium, rejected: suppress the lines
for the three other variables `migrate` refuses. Its refusal already names the
variable to unset, and dropping the lines would hide the refusal's cause.
