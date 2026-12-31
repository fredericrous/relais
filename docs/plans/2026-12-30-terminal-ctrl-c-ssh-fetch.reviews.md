## Full reviews (reference)

Round 1 (sonnet, all four approve-with-changes, all 11 findings applied):
- backend (56k, 162 s): mutant check is a race; fake ssh trap/marker order and
  polling; reset SIGINT in `pre_exec`; require `1 passed` and Linux CI.
- lang:rust (55k, 49 s): reset SIGINT, reuse the pty helpers; mutant race; 10 s
  exit limit.
- tui (41k, 41 s): stderr on the pty, so the terminal-only `fetching` line is
  printed and asserted.
- unix (42k, 42 s): `SIG_DFL` and marker order; mutant race; Linux not
  reproduced.

Round 2: tui, unix approve; lang:rust approve, carried (low): print the
transcript on every failing assertion, the exit wait included; backend
approve-with-changes, carried (medium): poll the transcript for `fetching`
before `^C` and for `interrupted` after the exit.

codex (gpt-6-astra): approve-with-changes. High, applied: the session leader's
exit sends SIGHUP, so the fake ssh ignores it. Medium, carried: the `rnd` pull
request workflow runs no platform test, so the Linux evidence is main's CI run
after the merge. Backend on the final body (20k, 26 s): approve.
