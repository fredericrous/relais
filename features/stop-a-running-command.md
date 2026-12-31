---
id: stop-a-running-command
code:
  - crates/greenlift-core/src/procs.rs:fn run_read_with_timeout(
  - crates/greenlift-core/src/procs.rs:fn terminate_and_wait(
  - crates/greenlift-core/src/procs.rs:const CANCEL_GRACE
  - crates/greenlift-core/src/procs.rs:static READS
  - crates/greenlift-core/src/procs.rs:fn second_asked(
  - crates/greenlift-core/src/procs.rs:fn stop_deferring(
  - crates/greenlift/src/cli/programme/launch/signals.rs:interrupt::reading()
  - crates/greenlift-programme/src/programme/load/git.rs:interrupt::reading()
  - crates/greenlift-programme/src/programme/load/fetch.rs:interrupt::reading()
---
# Stop a running command

## Scenarios

### first-stop-signal

**Trigger.** A person or a supervisor sends SIGINT or SIGTERM to a command that finishes its current step before it stops.
**Outcome.** The command does not die of the signal: it stops after its current step, and a child that watches the signal is ended.

### second-stop-signal-during-a-git-read

**Trigger.** The same signal comes again while a cancelled guarded read, or a git call of the programme load, has not ended yet.
**Outcome.** It is killed at once (a read's whole process group, the load's fetch's `git` alone), and the command lives on to stop.

### second-stop-signal-with-no-git-read

**Trigger.** The same signal comes again while no guarded read or load git call is supervised and no launch is under way.
**Outcome.** The process ends by that signal.

## Rules

- The first SIGINT or SIGTERM does not end a command that defers signals; a command that stops for it exits 130 (SIGINT) or 143 (SIGTERM).
- A guarded read is a read that `reap`, `stranded` or the forge client (the drive's included) makes to be ended by a signal, or a launch's catch-up call to the remote: its process group gets SIGTERM first, and what still runs 1 s later is killed.
- The programme load's fetch gets SIGTERM, sent to `git` alone, and is killed if it still runs 2 s later.
- Every other child that watches the signal, the programme load's other `git` calls included, gets no SIGTERM and no grace: it is killed at once; what a session probe started gets SIGTERM, and is killed 500 ms later.
- A child that does not watch the signal is not ended by it.
- A second signal of the same kind during a guarded read kills the read's group without waiting out the 1 s.
- A second signal of the same kind during a `git` call of the programme load does not end the process before that `git` is killed; the fetch's 2 s are cut short.
- A second signal of the same kind with no guarded read or load `git` call supervised and no launch under way ends the process by that signal, even while another child runs.
- From a launch's record to its session's start, a repeated signal does not end the process, guarded read or not.
- One SIGINT and one SIGTERM are two first signals, not a repeat.
- A signal the process inherited as ignored stays ignored.
- On a platform without Unix signals nothing is deferred.

## Notes

The views and `waits refresh` stop through another handler, which also takes SIGHUP; these Rules do not cover it.

After, per Scenario (the source of `depends_on`):

- `first-stop-signal`: -
- `second-stop-signal-during-a-git-read`: -
- `second-stop-signal-with-no-git-read`: -
