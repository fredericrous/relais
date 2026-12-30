+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# a signal during the drive's up-front fetch is tested

## Question

No test sends a signal during the drive's up-front fetch (elated-stream, greenlift PR #1657). All four new cases in `programme_drive.rs` pass `--no-fetch`, so the "fetch stopped; lock left" line has no test. Add one: a fake git hangs `fetch`, SIGINT the drive, check the exit code, no git left, and the line.

## Resolution

gist: a test sends SIGINT during the drive's up-front fetch and checks exit 130, no git left, and the "fetch stopped; lock left" line.

- `a_sigint_during_the_up_front_fetch_ends_the_drive_and_names_the_lock_left`
  in `crates/greenlift/tests/programme_drive.rs` runs `programme drive --all`
  without `--no-fetch`. A fake git hangs on `fetch --prune -q origin`; the test
  writes `refs/held.lock` during the hang, as the lock the fetch left, and
  signals the drive alone.
- It passed 10 runs of 10; the drive exited 93 to 161 ms after the signal.
- It fails when the `say_locks_left(…, "stopped")` call is removed (no lock
  line), and when the fetch no longer watches for a signal (exit after 10 s,
  its own backstop).
- No production code changed.
