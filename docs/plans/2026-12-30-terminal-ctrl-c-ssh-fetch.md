---
status: done
branch: prog/fleet-orchestrator/hale-stag-a-terminal-ctrl-c-during-an-ssh-fetch-is-not-nam
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/hale-stag-a-terminal-ctrl-c-during-an-ssh-fetch-is-not-nam
plan-id: p-01MB4ATN20DTXC7WQXPMXT1GPS
---
# A terminal Ctrl-C during an ssh fetch

## Review panel

👉 **Decide:** none — approve if a test is enough for a defect that did not reproduce.
📍 relais · 1 phase · 689 words · next: Phase 1: the pty test. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Verdicts:** tui, unix approve; backend, lang:rust, codex approve-with-changes; backend approves final; 3 carried; words 493 → 689 (×1.40).
**Changed by review:** the transcript is read from the pty; SIGINT reset; the fake ssh ignores SIGHUP.
📄 Full reviews: [2026-12-30-terminal-ctrl-c-ssh-fetch.reviews.md](2026-12-30-terminal-ctrl-c-ssh-fetch.reviews.md)

## Picture

```
 pty, ^C -> SIGINT to the foreground group
   drive (defers)   git (dies of SIGINT)   ssh (catches it, exits 255)
 stderr: greenlift: fetching alpha (--no-fetch skips)
         ^Cgreenlift: interrupted; nothing more was started
 never:  greenlift: <root>/alpha: fetch failed (...)
```

The terminal signals all three at once, so git ends by the signal and no
fetch is named.

## Goal

A person who types Ctrl-C while the drive fetches over ssh is told, from the
`^C` on, only that it was interrupted. A test holds that, at a real terminal.

## Finding

The suspected defect (ssh dies first, git exits 128 by itself, the fetch is
named failed) did not reproduce on 2026-12-30 (git 2.56.1, OpenSSH 10.2p1,
Darwin 25.5.0). A stand-in that defers SIGINT ran `git fetch` under a
pseudo-terminal with greenlift's ssh options, and `^C` was typed:

- 600 runs against a silent ssh server (during the handshake): git ended by
  SIGINT every time, none exited 128;
- 400 runs against a local `sshd` with the session established: the same.

The terminal signals git and ssh in one call, so git has the signal pending
before it can read its ssh's end of file. So `classify` in `fetch.rs` stays as
it is: the ticket asks for the change only if the fetch is named failed.
These runs were on Darwin only; Linux was not reproduced, and the new test is
the check there.

## Non-goals

Any change to `fetch.rs`, to the exit codes or to the `interrupted` line. A
signal sent to the ssh child alone, which no terminal does: that fetch failed
by itself and stays named. The race between the kernel's deliveries to git
and ssh is not forced.

## Behaviour

Unchanged. One new test in `crates/greenlift/tests/programme_drive.rs`:

- the drive runs as the leader of a new session whose controlling terminal is
  a pseudo-terminal (`procs::open_test_pty`, `procs::take_terminal_on_spawn`),
  with stdin and stderr on it, so the terminal-only `fetching` line is printed
  as a person sees it, and stdout in a file; the test drains the master into a
  transcript. SIGINT and SIGTERM are reset to `SIG_DFL` in `pre_exec`, as
  `held_under` does, since a background run inherits SIGINT ignored;
- `alpha`'s origin is an `ssh://` URL, and a fake `ssh` on `PATH` behaves as
  OpenSSH does on SIGINT: it catches it and exits 255. It installs the trap
  (which writes a marker) first, then writes its pid to `hung`, so `Held`'s
  drop ends it if the test fails, then sleeps in the foreground (no `&`, so no
  child outlives it holding git's stderr), for a bounded time. It ignores
  SIGHUP: the drive leads the session, so its exit hangs the group up, maybe
  before the ssh has written its marker. git is real;
- once the pid is written, the test writes `^C` (0x03) to the terminal;
- expected: exit 130 within 10 s; the ssh's marker, polled for, shows the whole
  group was signalled, not the drive alone; in the transcript the `fetching`
  line comes before `^C`, then the `interrupted` line, and nothing after `^C`
  names `alpha` or suggests `--no-fetch`; the ssh ends, polled for, since the
  drive waits for git only.

## Code review
- relais: backend, lang:rust, unix, tui

## Phases

- [x] Phase 1 — the pty test in `crates/greenlift/tests/programme_drive.rs`;
  the ticket's Resolution in
  `docs/programmes/fleet-orchestrator/hale-stag-a-terminal-ctrl-c-during-an-ssh-fetch-is-not-nam.md`.

## Decision log

- 2026-12-30 — test only: the defect did not reproduce. decided-by: agent
  (ADR-0080)
- 2026-12-30 — the fake ssh's foreground child writes the script's pid,
  instead of the script writing it before `sleep`: 3 of 20 runs typed `^C`
  while `sh` was still forking, and it never ran its trap. decided-by: agent
  (ADR-0080)

## Observed

- Unchanged source, started with SIGINT ignored: 100 runs of 100 passed.
- With the `None if pending` arm removed: 20 runs of 20 failed, each on
  `<root>/alpha: fetch failed (git fetch failed)`. The source was restored.
- `programme_drive` whole, `cargo clippy --workspace --all-targets -- -D
  warnings`, `cargo fmt --check` and `make lint-windows`: exit 0.
- Linux: not run.
- 2026-12-31, rebased onto 1eef19199e: `terminal_ctrl_c` 20 runs of 20 passed;
  `programme_drive` whole, 126 passed.
- After the review fixes: 50 runs of 50 passed at host load 17 to 25, about
  1.6 s each against limits of 5 to 10 s; clippy exit 0.
- 2026-12-31, after the exact-tail and `File` changes: `terminal_ctrl_c` 20 of
  20 passed, clippy and `make lint-windows` exit 0.
- relais run-663e0005127fe-722d (sonnet): blocked, `admission_wait_exhausted`;
  its test gate never got a host slot, so it accepted nothing. The checks
  above are the session's own.

## Verification

- `cargo test -p greenlift --test programme_drive terminal_ctrl_c` passes on
  the unchanged source, 20 runs of 20, each reporting `1 passed`, the runs
  started as a background job (SIGINT inherited ignored). Linux is not run
  here; main's CI runs it after the merge.
- With the `None if pending && ended_by_a_stop_signal(status)` arm of
  `classify` removed (not committed), 20 runs are made and the number failing
  on the `alpha` line is recorded; most must fail. A run can still pass when
  the poll loop sees the pending signal before git's end (`Asked::Signal`).
- `cargo test -p greenlift --test programme_drive`, `cargo clippy --workspace
  --all-targets -- -D warnings` and `make lint-windows`; the commit and push
  gates.

## Implementation review

- implementation-review: approve on the delta; two findings fixed (test name, exact tail); 99k, 48 s, delta 36k.
- backend, unix: approve, carried across the delta (73k, 55 s; 44k, 15 s).
- lang:rust: approve on the delta; `File` replaces libc read and write (41k, delta 18k).
- tui: approve on the delta; exact tail asserted (45k, delta 17k).
- deliberate: the signal-reset `pre_exec` stays repeated, as in this file's other tests.


<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=a505ec2a9722 -->
