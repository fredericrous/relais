---
id: stop-a-running-command
code:
  - crates/greenlift-core/src/procs.rs:fn run_read_with_timeout(
  - crates/greenlift-core/src/procs.rs:fn run_interruptible(
  - crates/greenlift-core/src/procs.rs:fn terminate_and_wait(
  - crates/greenlift-core/src/procs.rs:const CANCEL_GRACE
  - crates/greenlift-core/src/procs.rs:fn receive_unless_stopped
  - crates/greenlift-core/src/procs.rs:static READS
  - crates/greenlift-core/src/procs.rs:fn second_asked(
  - crates/greenlift-core/src/procs.rs:fn stop_deferring(
  - crates/greenlift/src/cli/programme/launch/signals.rs:interrupt::reading()
  - crates/greenlift/src/cli/programme/reap.rs:interrupt::reading()
  - crates/greenlift-programme/src/programme/load/git.rs:interrupt::reading()
  - crates/greenlift-programme/src/programme/load/fetch.rs:interrupt::reading()
  - crates/greenlift-programme/src/programme/reap.rs:run_interruptible(
  - crates/greenlift-programme/src/programme/repos/clone.rs:run_interruptible(
  - crates/greenlift-programme/src/programme/reclaim/repository/git.rs:run_interruptible(
  - crates/greenlift/src/cli/programme/stranded/repository.rs:fn fetch_board(
  - crates/greenlift/src/cli/programme/stranded/repository.rs:interrupt::reading()
  - crates/greenlift-programme/src/programme/reap/fetch.rs:fn fetch_process(
  - crates/greenlift-programme/src/programme/load/fetch.rs:fetch_locks::clear
---
# Stop a running command

## Scenarios

### first-stop-signal

**Trigger.** A person or a supervisor sends SIGINT or SIGTERM to a command that finishes its current step before it stops.
**Outcome.** The command does not die of the signal: it stops after its current step, and a child that watches the signal is ended.

### second-stop-signal-during-a-git-read

**Trigger.** The same signal comes again while a cancelled guarded read, a git call of the programme load, or a guarded run of `reclaim` or `repos clone` (`quiet_git`, `git_fed`, every run of the probe runner), or `reap`'s `programme launches` probe, has not ended yet.
**Outcome.** It is killed at once (the process group of a read or of a guarded run, the load's fetch's `git` alone), and the command lives on to stop. The launches probe's session is killed as after one signal, its 500 ms grace not cut short.

### second-stop-signal-with-no-git-read

**Trigger.** The same signal comes again while no guarded read, load git call or guarded run (`quiet_git`, `git_fed`, a probe runner's run) or launches probe of `reap` is supervised, no launch is under way and no lock sweep of `stranded`'s board fetch, of `reap`'s fetch, of `stranded`'s base fetch or of the programme load's fetch runs.
**Outcome.** The process ends by that signal.

## Rules

- The first SIGINT or SIGTERM does not end a command that defers signals; a command that stops for it exits 130 (SIGINT) or 143 (SIGTERM).
- A guarded read is a `git fetch` or `git ls-remote` that `reap`, or `stranded` while it acts on a branch, makes to be ended by a signal, `stranded`'s opening `git fetch`, a merge-line or forge client read (the drive's included), or a launch's catch-up call to the remote: its process group gets SIGTERM first, and what still runs 1 s later is killed, so a `git fetch` holding its ref locks can remove them before it ends (though a SIGTERM or SIGINT during its ref writes can leave a 0-byte lock, and on SIGKILL it removes none). `stranded`'s board read and the commands its probes run themselves are not guarded reads (they are guarded runs, below); the forge client's reads during a probe are guarded reads. The forge client's wait for a pull request's checks (`greengate ci wait`) is no guarded read either: it is killed at once.
- The programme load's fetch gets SIGTERM, sent to `git` alone, and is killed if it still runs 2 s later. It runs with `--no-auto-maintenance`. When its `git` ended by a signal, or exited non-zero with a signal pending, it removes the same ref locks as `reap`'s fetch (not the `reftable` or `shallow.lock` ones) under the same 2 s and 5 s rules; a `git` that exited with a code otherwise removes nothing. A repeated signal during that sweep does not end the process. Once the fetches ended, whatever way each failed, it says in repository order how many locks it removed and each that may stay.
- Every other child that watches the signal, the programme load's other `git` calls included, gets no SIGTERM and no grace: it is killed at once. So are a session probe and what runs in its process group; on Linux and macOS, what else runs in the probe's session gets SIGTERM, and what still runs 500 ms after the probe is stopped is killed.
- A child that does not watch the signal is not ended by it.
- A guarded run is one of these, which the first signal kills at once: `quiet_git` (`repos clone`'s clone, config and bundle put-back and `ls-remote`, the `remote get-url` and `rev-parse` of a checkout cloned again by hand, and `reclaim`'s fetch and `ls-remote`), `git_fed` (`reclaim`'s `rev-list`, `cat-file` and `bundle create`), and every run of the probe runner (`RealProbes`: `reclaim`'s probes, `stranded`'s board read and probe commands, the drive intake's `branch_tips`). `reclaim`'s removals and tool cleaners are not guarded runs.
- `stranded`'s board fetch removes the locks (ref locks, every `*.lock` under the common git directory's `reftable`, and its `shallow.lock`) modified since 2 s before it started (a concurrent git's in the same checkout included) (search and removal each stop starting filesystem calls after 5 s, and a lock that stays is said) whenever it was spawned and then ended without its own exit status or exited non-zero with a signal pending (past the 1 s grace, at a second signal or at its wall included): git removes its own only on SIGTERM and SIGINT (though one of these during its ref writes can leave a 0-byte lock, and on SIGKILL it removes none). A fetch whose process could not be spawned locked nothing: no lock is removed. Under `--dry-run` the fetch is `fetch origin --no-prune --no-auto-maintenance` and the sweep leaves `packed-refs.lock` and `packed-refs.new`.
- `reap`'s fetch (the lossless reap's included) and the fetch of the base `stranded` makes while it acts on a branch remove the same ref locks (not the `reftable` or `shallow.lock` ones), under the same 2 s, 5 s and stderr rules, when the fetch ended as a cancel, at its wall or by a signal, or exited non-zero with a signal pending, and its process group is dead. An own exit and a fetch that could not start remove nothing; a wait error or a group kill that was refused removes nothing either, and says why and that git may still be running. A repeated signal during that fetch kills its group without ending greenlift, as during any guarded read; one during its sweep is only recorded, as for the board fetch's. Their lines start with `greenlift: <checkout>:` and are said whatever `--quiet` says. A search root, or `refs` or `refs/remotes` above it, that is a symlink is not searched.
- A repeated signal of the same kind during `stranded`'s board fetch kills the fetch's group without ending greenlift, as during any guarded read; one during the lock sweep that follows is only recorded: the sweep finishes, then the command exits 130 or 143. The sweep says on stderr that it runs (and, when a signal stopped the fetch, that a repeat waits), and it says each lock it could not remove, or that it could not look, with what to do, whatever `--quiet` says. The first signal's line says a repeat quits once git ends and its locks are cleared.
- A SIGINT or SIGTERM that arrives during the `git rev-parse --git-common-dir` before `stranded`'s board fetch, `reap`'s fetch or `stranded`'s base fetch (a guarded run), or is pending when it returns, starts no fetch; one that arrives later ends the fetch as a guarded read.
- A second signal of the same kind during a guarded read kills the read's group without waiting out the 1 s.
- A second signal of the same kind during a `git` call of the programme load does not end the process before that `git` is killed; the fetch's 2 s are cut short.
- A second signal of the same kind during a guarded run does not end the process before that child's process group is killed.
- A second signal of the same kind during `reap`'s `programme launches` probe (the drive tick's reap runs the same probe) does not end the process before the probe's session is killed; the 500 ms grace is not cut short.
- After greenlift killed a child of its shared runner (a cancel or the wall), a second signal of the same kind ends each wait for its stdout, stderr and stdin within 50 ms, about 150 ms in all, and an output cut that way reads as partial. Without one, each wait lasts at most 5 s. A child that ended by itself keeps the 5 s.
- A second signal of the same kind with no guarded read, load `git` call, guarded run or launches probe of `reap` supervised, no launch under way and no lock sweep of `stranded`'s board fetch, `reap`'s fetch, `stranded`'s base fetch or the programme load's fetch under way ends the process by that signal, even while another child runs.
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
