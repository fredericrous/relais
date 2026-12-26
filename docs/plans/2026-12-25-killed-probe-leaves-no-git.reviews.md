# Full reviews: a killed probe leaves no git child running

Round 1, body ce7fcccf20e5; round 2, body c5e543384b47. All seats on sonnet.

## Round 1

- **backend**, approve-with-changes (46k tokens, 58 s). 1 blocking: `setsid`
  fails with EPERM, since `pass_command` and `run_with_timeout` both set
  `process_group(0)`. 2 high: the scan belongs between `kill_group` and
  `child.wait()`, and the unreaped probe must not count as left. 3 medium:
  survivor pids have no route to the error. 4 medium: no test for the orphan
  case or the suffix. All accepted.
- **lang:rust**, approve-with-changes (37k, 62 s). The same four points; the
  fixtures use `/bin/sh` and `perl` instead of the re-executed test binary.
- **tui**, approve-with-changes (28k, 28 s). 1 blocking: EPERM. 2 medium: cap
  the pid list and cover both callers. 3 low: say when the list cannot be
  read. Accepted, without the suggested `ps` command, to keep the line short.
- **unix**, approve-with-changes (42k, 41 s). 1 high: EPERM. 2 high: exclude
  the leader and zombies. 3 low: a typed route after the stderr tail. Accepted.

## Round 2

- **backend**, approve-with-changes (43k, 117 s). All resolved. Low, carried:
  one pure helper for the error suffix, driven by the test.
- **lang:rust**, approve-with-changes (33k, 30 s). All resolved. Low, carried:
  test the composer and the 5-pid cap as pure functions.
- **tui**, approve-with-changes (30k, 23 s). All resolved. Low, carried: reap
  prints its whole stderr, so its detail goes right after `timed out`.
- **unix**, approve (35k, 32 s).

## Codex

No review: usage limit until 2026-12-26 (exit 1).
